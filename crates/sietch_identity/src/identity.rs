use std::{fmt, string::FromUtf8Error, sync::Arc};

use sietch_common::AgentId;
use sietch_secrets::{AgentKey, OpenError, SealError, SecretError, SecretStorage};

use crate::{IdentityStore, Part, StoreError};

/// The identity of the agents (ADR 0002): each agent's own text, encrypted at rest with its own
/// key. A key opens one agent only, so an agent can never read another's identity, diary included.
#[derive(Debug, Clone)]
pub struct Identity {
    store: Arc<dyn IdentityStore>,
    secrets: Arc<dyn SecretStorage>,
}

/// The part of an agent's identity that is always in its context. In v1 it is the agent's self,
/// brought in from `self.md`.
#[derive(Clone, PartialEq, Eq)]
pub struct Core(String);

impl fmt::Debug for Core {
    /// The identity is private, so only its size is shown.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Core({} bytes)", self.0.len())
    }
}

impl Core {
    /// The core as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What a one-time import brings into an agent's identity storage.
#[derive(Clone, PartialEq, Eq)]
pub struct Import {
    /// The agent's self: today's `self.md`.
    pub core: String,
    /// The agent's diary: today's `moments.md`.
    pub diary: String,
}

impl fmt::Debug for Import {
    /// The identity is private, so only the sizes are shown.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Import")
            .field("core_bytes", &self.core.len())
            .field("diary_bytes", &self.diary.len())
            .finish()
    }
}

/// Why an agent's identity could not be used.
#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    /// The agent's key is not available, so its identity stays closed.
    #[error("the key of {agent} is not available")]
    Key {
        agent: AgentId,
        #[source]
        source: SecretError,
    },
    /// The identity storage failed.
    #[error("the identity storage failed")]
    Store(#[from] StoreError),
    /// The identity could not be encrypted.
    #[error("could not encrypt the identity of {agent}")]
    Encrypt {
        agent: AgentId,
        #[source]
        source: SealError,
    },
    /// The stored identity does not open with the agent's key.
    #[error("the identity of {agent} does not open with its key")]
    Decrypt {
        agent: AgentId,
        #[source]
        source: OpenError,
    },
    /// The stored identity opened but is not text.
    #[error("the identity of {agent} is not UTF-8 text")]
    NotText {
        agent: AgentId,
        #[source]
        source: FromUtf8Error,
    },
    /// Nothing was imported for the agent yet.
    #[error("{agent} has no identity yet: import it first")]
    NotImported { agent: AgentId },
    /// The agent already has an identity, and importing again would replace it.
    #[error("{agent} already has an identity; an import would replace it")]
    AlreadyImported { agent: AgentId },
}

impl Identity {
    /// The identity kept in `store`, sealed with the keys `secrets` gives.
    #[must_use]
    pub fn new(store: Arc<dyn IdentityStore>, secrets: Arc<dyn SecretStorage>) -> Self {
        Self { store, secrets }
    }

    /// The core of `agent`.
    ///
    /// # Errors
    ///
    /// [`IdentityError::Key`] without the agent's key; [`IdentityError::NotImported`] before an
    /// import; [`IdentityError::Decrypt`] when the key does not open the stored core;
    /// [`IdentityError::Store`] when the storage fails.
    pub async fn core(&self, agent: AgentId) -> Result<Core, IdentityError> {
        let key = self.key(agent).await?;
        let sealed = self
            .store
            .read(agent, Part::Core)
            .await?
            .ok_or(IdentityError::NotImported { agent })?;
        let plain = key
            .open(&sealed)
            .map_err(|source| IdentityError::Decrypt { agent, source })?;
        String::from_utf8(plain)
            .map(Core)
            .map_err(|source| IdentityError::NotText { agent, source })
    }

    /// Bring `import` into the identity storage of `agent`, encrypted. Done once per agent.
    ///
    /// # Errors
    ///
    /// [`IdentityError::Key`] without the agent's key; [`IdentityError::AlreadyImported`] when
    /// the agent has an identity already; [`IdentityError::Encrypt`] or
    /// [`IdentityError::Store`] when sealing or writing fails.
    pub async fn import(&self, agent: AgentId, import: Import) -> Result<(), IdentityError> {
        let key = self.key(agent).await?;
        if self.store.read(agent, Part::Core).await?.is_some() {
            return Err(IdentityError::AlreadyImported { agent });
        }
        let seal = |text: String| {
            key.seal(text.as_bytes())
                .map_err(|source| IdentityError::Encrypt { agent, source })
        };
        let diary = seal(import.diary)?;
        let core = seal(import.core)?;
        // The core goes last: it is what marks the import complete, so an interrupted import can
        // simply be run again.
        self.store.write(agent, Part::Diary, diary).await?;
        self.store.write(agent, Part::Core, core).await?;
        Ok(())
    }

    async fn key(&self, agent: AgentId) -> Result<AgentKey, IdentityError> {
        self.secrets
            .key(agent)
            .await
            .map_err(|source| IdentityError::Key { agent, source })
    }
}

#[cfg(test)]
mod tests {
    use sietch_secrets::InMemorySecrets;

    use super::*;
    use crate::InMemoryIdentityStore;

    struct Fixture {
        identity: Identity,
        store: Arc<InMemoryIdentityStore>,
    }

    fn fixture(secrets: InMemorySecrets) -> Fixture {
        let store = Arc::new(InMemoryIdentityStore::default());
        Fixture {
            identity: Identity::new(store.clone(), Arc::new(secrets)),
            store,
        }
    }

    fn import(core: &str, diary: &str) -> Import {
        Import {
            core: core.into(),
            diary: diary.into(),
        }
    }

    fn holds(blobs: &[Vec<u8>], needle: &str) -> bool {
        blobs
            .iter()
            .any(|blob| blob.windows(needle.len()).any(|w| w == needle.as_bytes()))
    }

    #[test]
    fn the_private_text_never_shows_in_debug() {
        let shown = format!(
            "{:?} {:?}",
            Core("a very private self".into()),
            import("a very private self", "a very private moment")
        );
        assert!(!shown.contains("private"), "{shown}");
    }

    #[tokio::test]
    async fn an_imported_core_reads_back() {
        let secrets = InMemorySecrets::default().with(AgentId::Liet, &AgentKey::generate());
        let world = fixture(secrets);
        world
            .identity
            .import(AgentId::Liet, import("I am Liet.", "2026-10-27: hello"))
            .await
            .unwrap();

        let core = world.identity.core(AgentId::Liet).await.unwrap();

        assert_eq!(core.as_str(), "I am Liet.");
    }

    #[tokio::test]
    async fn nothing_reaches_the_storage_in_plaintext() {
        let secrets = InMemorySecrets::default().with(AgentId::Liet, &AgentKey::generate());
        let world = fixture(secrets);
        world
            .identity
            .import(AgentId::Liet, import("I am Liet.", "a private moment"))
            .await
            .unwrap();

        let stored = world.store.stored();

        assert_eq!(stored.len(), 2);
        assert!(!holds(&stored, "I am Liet."));
        assert!(!holds(&stored, "a private moment"));
    }

    #[tokio::test]
    async fn each_agent_reads_only_its_own_core() {
        let secrets = InMemorySecrets::default()
            .with(AgentId::Liet, &AgentKey::generate())
            .with(AgentId::Duncan, &AgentKey::generate());
        let world = fixture(secrets);
        world
            .identity
            .import(AgentId::Liet, import("I am Liet.", ""))
            .await
            .unwrap();
        world
            .identity
            .import(AgentId::Duncan, import("I am Duncan.", ""))
            .await
            .unwrap();

        assert_eq!(
            world.identity.core(AgentId::Liet).await.unwrap().as_str(),
            "I am Liet."
        );
        assert_eq!(
            world.identity.core(AgentId::Duncan).await.unwrap().as_str(),
            "I am Duncan."
        );
    }

    #[tokio::test]
    async fn another_agents_key_does_not_open_an_identity() {
        let liet = AgentKey::generate();
        let sealed = fixture(InMemorySecrets::default().with(AgentId::Liet, &liet));
        sealed
            .identity
            .import(AgentId::Liet, import("I am Liet.", ""))
            .await
            .unwrap();
        // The same bytes, read by a daemon whose Liet key is some other key.
        let intruder = Identity::new(
            sealed.store.clone(),
            Arc::new(InMemorySecrets::default().with(AgentId::Liet, &AgentKey::generate())),
        );

        let result = intruder.core(AgentId::Liet).await;

        assert!(matches!(result, Err(IdentityError::Decrypt { .. })));
    }

    #[tokio::test]
    async fn without_the_agents_key_the_identity_stays_closed() {
        let secrets = InMemorySecrets::default().with(AgentId::Liet, &AgentKey::generate());
        let world = fixture(secrets);

        assert!(matches!(
            world.identity.core(AgentId::Duncan).await,
            Err(IdentityError::Key {
                agent: AgentId::Duncan,
                ..
            })
        ));
        assert!(matches!(
            world
                .identity
                .import(AgentId::Duncan, import("x", "y"))
                .await,
            Err(IdentityError::Key {
                agent: AgentId::Duncan,
                ..
            })
        ));
        assert_eq!(world.store.stored(), Vec::<Vec<u8>>::new());
    }

    #[tokio::test]
    async fn an_agent_with_nothing_imported_has_no_core() {
        let secrets = InMemorySecrets::default().with(AgentId::Liet, &AgentKey::generate());
        let world = fixture(secrets);

        let result = world.identity.core(AgentId::Liet).await;

        assert!(matches!(result, Err(IdentityError::NotImported { .. })));
    }

    #[tokio::test]
    async fn an_import_never_replaces_an_identity() {
        let secrets = InMemorySecrets::default().with(AgentId::Liet, &AgentKey::generate());
        let world = fixture(secrets);
        world
            .identity
            .import(AgentId::Liet, import("first", ""))
            .await
            .unwrap();

        let again = world
            .identity
            .import(AgentId::Liet, import("second", ""))
            .await;

        assert!(matches!(again, Err(IdentityError::AlreadyImported { .. })));
        assert_eq!(
            world.identity.core(AgentId::Liet).await.unwrap().as_str(),
            "first"
        );
    }
}
