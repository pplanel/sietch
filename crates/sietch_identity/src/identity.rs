use std::{collections::HashMap, fmt, string::FromUtf8Error, sync::Arc};

use sietch_common::{AgentId, Timestamp};
use sietch_secrets::{AgentKey, OpenError, SealError, SecretError, SecretStorage};
use tokio::sync::Mutex;

use crate::{IdentityStore, Part, StoreError};

/// The identity of the agents (ADR 0002): each agent's own text, encrypted at rest with its own
/// key. A key opens one agent only, so an agent can never read another's identity, diary included.
#[derive(Debug, Clone)]
pub struct Identity {
    store: Arc<dyn IdentityStore>,
    secrets: Arc<dyn SecretStorage>,
    /// One writer per agent: concurrent writes to an agent's identity wait their turn.
    writers: Arc<HashMap<AgentId, Mutex<()>>>,
}

/// A version of a part of an agent's identity. Every change makes the next one; none is ever
/// deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version(pub u64);

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "v{}", self.0)
    }
}

/// An entry for an agent's diary: what happened, and the evidence that it did. The diary only
/// records with evidence (ADR 0005).
#[derive(Clone, PartialEq, Eq)]
pub struct DiaryEntry {
    text: String,
    evidence: String,
}

impl fmt::Debug for DiaryEntry {
    /// The diary is private, so only the sizes are shown.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DiaryEntry")
            .field("text_bytes", &self.text.len())
            .field("evidence_bytes", &self.evidence.len())
            .finish()
    }
}

/// Why a diary entry was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DiaryError {
    /// The entry says nothing.
    #[error("the entry is blank")]
    Blank,
    /// The entry has no evidence; the diary records only what happened.
    #[error("the entry has no evidence")]
    NoEvidence,
}

impl DiaryEntry {
    /// The entry `text`, backed by `evidence`.
    ///
    /// # Errors
    /// [`DiaryError::Blank`] when `text` is blank; [`DiaryError::NoEvidence`] when `evidence`
    /// is.
    pub fn new(text: impl Into<String>, evidence: impl Into<String>) -> Result<Self, DiaryError> {
        let (text, evidence) = (text.into(), evidence.into());
        if text.trim().is_empty() {
            return Err(DiaryError::Blank);
        }
        if evidence.trim().is_empty() {
            return Err(DiaryError::NoEvidence);
        }
        Ok(Self { text, evidence })
    }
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
    /// The next version was saved, but applying it failed: the identity is as it was, and the
    /// next version stays kept. An operational error.
    #[error("{agent}'s {version} was saved but could not be applied")]
    Apply {
        agent: AgentId,
        version: Version,
        #[source]
        source: StoreError,
    },
    /// No such version is kept.
    #[error("{agent} has no {version}")]
    NoVersion { agent: AgentId, version: Version },
}

impl Identity {
    /// The identity kept in `store`, sealed with the keys `secrets` gives.
    #[must_use]
    pub fn new(store: Arc<dyn IdentityStore>, secrets: Arc<dyn SecretStorage>) -> Self {
        let writers = AgentId::ALL
            .iter()
            .map(|&agent| (agent, Mutex::new(())))
            .collect();
        Self {
            store,
            secrets,
            writers: Arc::new(writers),
        }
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
        self.store
            .write_version(agent, Part::Diary, 1, diary.clone())
            .await?;
        self.store
            .write_version(agent, Part::Core, 1, core.clone())
            .await?;
        self.store.write(agent, Part::Diary, diary).await?;
        self.store.write(agent, Part::Core, core).await?;
        Ok(())
    }

    /// Add `entry` to the diary of `agent`, at `at`, through the versioned write.
    ///
    /// # Errors
    ///
    /// As [`Self::core`] for opening the diary, and [`IdentityError::Apply`] when the next
    /// version was saved but not applied.
    pub async fn write_diary(
        &self,
        agent: AgentId,
        entry: DiaryEntry,
        at: Timestamp,
    ) -> Result<Version, IdentityError> {
        let _writer = self.writer(agent).await;
        let key = self.key(agent).await?;
        let diary = self
            .open(agent, &key, Part::Diary)
            .await?
            .unwrap_or_default();
        let added = format!(
            "{diary}\n\n## {}\n\n{}\n\nEvidence: {}\n",
            at.unix_millis(),
            entry.text.trim(),
            entry.evidence.trim()
        );
        self.change(agent, &key, Part::Diary, &added).await
    }

    /// The diary entries of `agent` holding every word of `query`, ignoring case, at most
    /// `limit` of them, the latest first.
    ///
    /// # Errors
    ///
    /// As [`Self::core`].
    pub async fn search_diary(
        &self,
        agent: AgentId,
        query: &str,
        limit: usize,
    ) -> Result<Vec<String>, IdentityError> {
        let key = self.key(agent).await?;
        let diary = self
            .open(agent, &key, Part::Diary)
            .await?
            .unwrap_or_default();
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        Ok(diary
            .rsplit("\n## ")
            .filter(|entry| {
                let entry = entry.to_lowercase();
                !words.is_empty() && words.iter().all(|word| entry.contains(word))
            })
            .take(limit)
            .map(|entry| entry.trim().to_owned())
            .collect())
    }

    /// Change `agent`'s core to `core`, through the versioned write. Self evolution, a process
    /// apart from sessions, writes the self through this.
    ///
    /// # Errors
    ///
    /// As [`Self::write_diary`].
    pub async fn write_core(&self, agent: AgentId, core: &str) -> Result<Version, IdentityError> {
        let _writer = self.writer(agent).await;
        let key = self.key(agent).await?;
        self.change(agent, &key, Part::Core, core).await
    }

    /// The versions of `agent`'s core, oldest first.
    ///
    /// # Errors
    ///
    /// [`IdentityError::Store`] when the storage fails.
    pub async fn core_versions(&self, agent: AgentId) -> Result<Vec<Version>, IdentityError> {
        Ok(self
            .store
            .versions(agent, Part::Core)
            .await?
            .into_iter()
            .map(Version)
            .collect())
    }

    /// Bring `agent`'s core back to `version`: its text becomes the next version, so nothing in
    /// between is lost.
    ///
    /// # Errors
    ///
    /// [`IdentityError::NoVersion`] when that version is not kept; as [`Self::write_diary`]
    /// otherwise.
    pub async fn roll_back_core(
        &self,
        agent: AgentId,
        version: Version,
    ) -> Result<Version, IdentityError> {
        let _writer = self.writer(agent).await;
        let key = self.key(agent).await?;
        let sealed = self
            .store
            .read_version(agent, Part::Core, version.0)
            .await?
            .ok_or(IdentityError::NoVersion { agent, version })?;
        let text = unseal(agent, &key, &sealed)?;
        self.change(agent, &key, Part::Core, &text).await
    }

    /// Write `text` as `part` of `agent` (ADR 0005): it is saved as the next version, then
    /// applied. If applying fails, the identity stays as it was and the next version stays kept.
    /// The caller holds the agent's writer.
    async fn change(
        &self,
        agent: AgentId,
        key: &AgentKey,
        part: Part,
        text: &str,
    ) -> Result<Version, IdentityError> {
        let mut latest = self
            .store
            .versions(agent, part)
            .await?
            .last()
            .copied()
            .unwrap_or(0);
        if latest == 0 {
            // An identity from before versions: keep what it holds now as the first one.
            if let Some(current) = self.store.read(agent, part).await? {
                self.store.write_version(agent, part, 1, current).await?;
                latest = 1;
            }
        }
        let next = Version(latest + 1);
        let sealed = key
            .seal(text.as_bytes())
            .map_err(|source| IdentityError::Encrypt { agent, source })?;
        self.store
            .write_version(agent, part, next.0, sealed.clone())
            .await?;
        self.store
            .write(agent, part, sealed)
            .await
            .map_err(|source| {
                tracing::error!(%agent, version = %next, error = %source, "an identity version was saved but not applied");
                IdentityError::Apply {
                    agent,
                    version: next,
                    source,
                }
            })?;
        Ok(next)
    }

    /// The text of `part` of `agent`, if any was written.
    async fn open(
        &self,
        agent: AgentId,
        key: &AgentKey,
        part: Part,
    ) -> Result<Option<String>, IdentityError> {
        self.store
            .read(agent, part)
            .await?
            .map(|sealed| unseal(agent, key, &sealed))
            .transpose()
    }

    /// Wait for `agent`'s writer. Every agent has one, built in [`Self::new`].
    async fn writer(&self, agent: AgentId) -> Option<tokio::sync::MutexGuard<'_, ()>> {
        match self.writers.get(&agent) {
            Some(writer) => Some(writer.lock().await),
            None => None,
        }
    }

    async fn key(&self, agent: AgentId) -> Result<AgentKey, IdentityError> {
        self.secrets
            .key(agent)
            .await
            .map_err(|source| IdentityError::Key { agent, source })
    }
}

/// The text sealed in `sealed`, opened with `agent`'s `key`.
fn unseal(agent: AgentId, key: &AgentKey, sealed: &[u8]) -> Result<String, IdentityError> {
    let plain = key
        .open(sealed)
        .map_err(|source| IdentityError::Decrypt { agent, source })?;
    String::from_utf8(plain).map_err(|source| IdentityError::NotText { agent, source })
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

        // The core and the diary, each current and as its first version.
        assert_eq!(stored.len(), 4);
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
