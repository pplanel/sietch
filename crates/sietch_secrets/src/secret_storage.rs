use std::{
    collections::HashMap,
    fmt,
    io::{self, ErrorKind},
    os::unix::fs::PermissionsExt,
    path::PathBuf,
};

use futures::future::BoxFuture;
use secrecy::{ExposeSecret, SecretString};
use sietch_common::AgentId;
use tokio::{fs, io::AsyncWriteExt};

use crate::AgentKey;

/// Where an agent's key comes from. The key is never bound to a Mac's hardware (ADR 0002), so an
/// agent can run on any machine that can reach its key.
pub trait SecretStorage: Send + Sync + fmt::Debug {
    /// The key of `agent`.
    ///
    /// # Errors
    ///
    /// [`SecretError::Missing`] when there is none; the other variants when it cannot be read or
    /// is not a valid key.
    fn key(&self, agent: AgentId) -> BoxFuture<'_, Result<AgentKey, SecretError>>;
}

/// Why an agent's key could not be had.
#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    /// No key exists for the agent.
    #[error("there is no key for {agent}")]
    Missing { agent: AgentId },
    /// The key exists but could not be read.
    #[error("could not read the key of {agent}")]
    Unreadable {
        agent: AgentId,
        #[source]
        source: io::Error,
    },
    /// The key file can be read by users other than its owner.
    #[error("the key file of {agent} has mode {mode:o}; only its owner may access it")]
    TooOpen { agent: AgentId, mode: u32 },
    /// The key is not an `age` secret key.
    #[error("the key of {agent} is not a valid age secret key")]
    Invalid { agent: AgentId },
    /// A key already exists, and replacing it would lock the agent out of its identity.
    #[error("a key for {agent} already exists")]
    Exists { agent: AgentId },
}

/// Keys kept as one file per agent, `<dir>/<agent>.key`, owner-only (mode 0600). A file written by
/// `age-keygen` works too.
#[derive(Debug, Clone)]
pub struct KeyFiles {
    dir: PathBuf,
}

impl KeyFiles {
    /// Keys under `dir`.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn path(&self, agent: AgentId) -> PathBuf {
        self.dir.join(format!("{agent}.key"))
    }

    /// Create a new random key for `agent`, owner-only. Never replaces a key.
    ///
    /// # Errors
    ///
    /// [`SecretError::Exists`] when the agent already has one; [`SecretError::Unreadable`] when
    /// the file cannot be written.
    pub async fn generate(&self, agent: AgentId) -> Result<(), SecretError> {
        let unreadable = |source| SecretError::Unreadable { agent, source };
        fs::create_dir_all(&self.dir).await.map_err(unreadable)?;
        let mut file = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(self.path(agent))
            .await
        {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                return Err(SecretError::Exists { agent });
            }
            Err(error) => return Err(unreadable(error)),
        };
        // Written in two parts so the secret is never copied into a plain `String`.
        let secret = AgentKey::generate().to_secret();
        file.write_all(secret.expose_secret().as_bytes())
            .await
            .map_err(unreadable)?;
        file.write_all(b"\n").await.map_err(unreadable)?;
        file.flush().await.map_err(unreadable)
    }
}

impl SecretStorage for KeyFiles {
    fn key(&self, agent: AgentId) -> BoxFuture<'_, Result<AgentKey, SecretError>> {
        Box::pin(async move {
            let path = self.path(agent);
            let unreadable = |source| SecretError::Unreadable { agent, source };
            let mode = match fs::metadata(&path).await {
                Ok(metadata) => metadata.permissions().mode() & 0o777,
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    return Err(SecretError::Missing { agent });
                }
                Err(error) => return Err(unreadable(error)),
            };
            if mode & 0o077 != 0 {
                return Err(SecretError::TooOpen { agent, mode });
            }
            // Held as a secret from the moment it is read, so it is wiped when dropped.
            let text = SecretString::from(fs::read_to_string(&path).await.map_err(unreadable)?);
            parse_key_file(&text).ok_or(SecretError::Invalid { agent })
        })
    }
}

/// The key a key file holds: its first `AGE-SECRET-KEY-` line, so `age-keygen` comments are fine.
fn parse_key_file(text: &SecretString) -> Option<AgentKey> {
    let line = text
        .expose_secret()
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("AGE-SECRET-KEY-"))?;
    AgentKey::parse(&SecretString::from(line)).ok()
}

/// Keys held in memory, for tests.
#[derive(Default)]
pub struct InMemorySecrets {
    keys: HashMap<AgentId, SecretString>,
}

impl InMemorySecrets {
    /// These secrets plus `key` for `agent`.
    #[must_use]
    pub fn with(mut self, agent: AgentId, key: &AgentKey) -> Self {
        self.keys.insert(agent, key.to_secret());
        self
    }
}

impl fmt::Debug for InMemorySecrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InMemorySecrets")
            .field("agents", &self.keys.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl SecretStorage for InMemorySecrets {
    fn key(&self, agent: AgentId) -> BoxFuture<'_, Result<AgentKey, SecretError>> {
        Box::pin(async move {
            let secret = self
                .keys
                .get(&agent)
                .ok_or(SecretError::Missing { agent })?;
            AgentKey::parse(secret).map_err(|_| SecretError::Invalid { agent })
        })
    }
}

#[cfg(test)]
mod tests {
    use std::{fs::Permissions, path::Path};

    use super::*;

    fn write_key(dir: &Path, agent: AgentId, text: &str, mode: u32) -> io::Result<()> {
        let path = dir.join(format!("{agent}.key"));
        std::fs::write(&path, text)?;
        std::fs::set_permissions(path, Permissions::from_mode(mode))
    }

    #[tokio::test]
    async fn a_generated_key_is_read_back_and_opens_what_it_sealed() {
        let dir = tempfile::tempdir().unwrap();
        let keys = KeyFiles::new(dir.path());
        keys.generate(AgentId::Liet).await.unwrap();

        let first = keys.key(AgentId::Liet).await.unwrap();
        let again = keys.key(AgentId::Liet).await.unwrap();

        assert_eq!(again.open(&first.seal(b"me").unwrap()).unwrap(), b"me");
    }

    #[tokio::test]
    async fn a_generated_key_file_is_owner_only() {
        let dir = tempfile::tempdir().unwrap();
        KeyFiles::new(dir.path())
            .generate(AgentId::Duncan)
            .await
            .unwrap();

        let mode = std::fs::metadata(dir.path().join("duncan.key"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[tokio::test]
    async fn a_key_is_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let keys = KeyFiles::new(dir.path());
        keys.generate(AgentId::Liet).await.unwrap();
        let before = std::fs::read(dir.path().join("liet.key")).unwrap();

        let again = keys.generate(AgentId::Liet).await;

        assert!(matches!(again, Err(SecretError::Exists { .. })));
        assert_eq!(std::fs::read(dir.path().join("liet.key")).unwrap(), before);
    }

    #[tokio::test]
    async fn an_agent_without_a_key_file_has_no_key() {
        let dir = tempfile::tempdir().unwrap();
        let result = KeyFiles::new(dir.path()).key(AgentId::Thufir).await;
        assert!(matches!(result, Err(SecretError::Missing { .. })));
    }

    #[tokio::test]
    async fn a_key_file_others_can_read_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let secret = AgentKey::generate().to_secret();
        write_key(dir.path(), AgentId::Liet, secret.expose_secret(), 0o644).unwrap();

        let result = KeyFiles::new(dir.path()).key(AgentId::Liet).await;

        assert!(matches!(
            result,
            Err(SecretError::TooOpen { mode: 0o644, .. })
        ));
    }

    #[tokio::test]
    async fn a_file_made_by_age_keygen_is_accepted() {
        let dir = tempfile::tempdir().unwrap();
        let secret = AgentKey::generate().to_secret();
        let text = format!(
            "# created: 2026-10-27T12:00:00Z\n# public key: age1…\n{}\n",
            secret.expose_secret()
        );
        write_key(dir.path(), AgentId::Liet, &text, 0o600).unwrap();

        assert!(KeyFiles::new(dir.path()).key(AgentId::Liet).await.is_ok());
    }

    #[tokio::test]
    async fn a_file_with_no_key_in_it_is_invalid() {
        let dir = tempfile::tempdir().unwrap();
        write_key(dir.path(), AgentId::Liet, "not a key\n", 0o600).unwrap();

        let result = KeyFiles::new(dir.path()).key(AgentId::Liet).await;

        assert!(matches!(result, Err(SecretError::Invalid { .. })));
    }

    #[tokio::test]
    async fn in_memory_secrets_answer_only_for_their_agents() {
        let secrets = InMemorySecrets::default().with(AgentId::Liet, &AgentKey::generate());

        assert!(secrets.key(AgentId::Liet).await.is_ok());
        assert!(matches!(
            secrets.key(AgentId::Duncan).await,
            Err(SecretError::Missing { .. })
        ));
    }
}
