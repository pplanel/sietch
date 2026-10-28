use std::{
    collections::{HashMap, hash_map::Entry},
    fmt, io,
    io::ErrorKind,
    path::PathBuf,
    sync::{Mutex, PoisonError},
};

use futures::future::BoxFuture;
use sietch_common::AgentId;
use tokio::fs;

/// The parts of an agent's identity, each stored on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    /// What the agent always has in its context.
    Core,
    /// Its journal.
    Diary,
}

impl Part {
    const fn file_name(self) -> &'static str {
        match self {
            Self::Core => "core.age",
            Self::Diary => "diary.age",
        }
    }

    const fn versions_dir(self) -> &'static str {
        match self {
            Self::Core => "core.versions",
            Self::Diary => "diary.versions",
        }
    }
}

/// Where the identity of the agents lives, as opaque bytes. [`crate::Identity`] encrypts before
/// writing and decrypts after reading, so a store never sees plaintext.
pub trait IdentityStore: Send + Sync + fmt::Debug {
    /// The bytes stored for `part` of `agent`, or `None` if nothing was ever written.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the storage cannot be read.
    fn read(
        &self,
        agent: AgentId,
        part: Part,
    ) -> BoxFuture<'_, Result<Option<Vec<u8>>, StoreError>>;

    /// Replace the bytes stored for `part` of `agent` with `bytes`, whole or not at all.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the storage cannot be written; the previous bytes are then intact.
    fn write(
        &self,
        agent: AgentId,
        part: Part,
        bytes: Vec<u8>,
    ) -> BoxFuture<'_, Result<(), StoreError>>;

    /// Keep `bytes` as `version` of `part` of `agent`. Versions are never deleted or replaced.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the storage cannot be written, or [`StoreError::VersionExists`] when
    /// that version is already kept.
    fn write_version(
        &self,
        agent: AgentId,
        part: Part,
        version: u64,
        bytes: Vec<u8>,
    ) -> BoxFuture<'_, Result<(), StoreError>>;

    /// The bytes kept as `version` of `part` of `agent`, if any.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the storage cannot be read.
    fn read_version(
        &self,
        agent: AgentId,
        part: Part,
        version: u64,
    ) -> BoxFuture<'_, Result<Option<Vec<u8>>, StoreError>>;

    /// The versions kept of `part` of `agent`, in increasing order.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the storage cannot be read.
    fn versions(&self, agent: AgentId, part: Part) -> BoxFuture<'_, Result<Vec<u64>, StoreError>>;
}

/// An identity store that could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Reading `path` failed.
    #[error("could not read {}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// Writing `path` failed.
    #[error("could not write {}", path.display())]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// A version is kept already; versions are never replaced.
    #[error("version {version} is kept already")]
    VersionExists { version: u64 },
}

/// Identity kept as files, `<root>/<agent>/<part>.age`. Only ciphertext reaches the disk, so
/// the folder can be copied or synced between machines.
#[derive(Debug, Clone)]
pub struct LocalIdentityStore {
    root: PathBuf,
}

impl LocalIdentityStore {
    /// An identity store under `root`.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn path(&self, agent: AgentId, part: Part) -> PathBuf {
        self.root.join(agent.as_str()).join(part.file_name())
    }

    fn versions_dir(&self, agent: AgentId, part: Part) -> PathBuf {
        self.root.join(agent.as_str()).join(part.versions_dir())
    }

    fn version_path(&self, agent: AgentId, part: Part, version: u64) -> PathBuf {
        self.versions_dir(agent, part)
            .join(format!("{version}.age"))
    }
}

impl IdentityStore for LocalIdentityStore {
    fn read(
        &self,
        agent: AgentId,
        part: Part,
    ) -> BoxFuture<'_, Result<Option<Vec<u8>>, StoreError>> {
        Box::pin(async move {
            let path = self.path(agent, part);
            match fs::read(&path).await {
                Ok(bytes) => Ok(Some(bytes)),
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
                Err(source) => Err(StoreError::Read { path, source }),
            }
        })
    }

    fn write(
        &self,
        agent: AgentId,
        part: Part,
        bytes: Vec<u8>,
    ) -> BoxFuture<'_, Result<(), StoreError>> {
        Box::pin(async move {
            let path = self.path(agent, part);
            let write = |source| StoreError::Write {
                path: path.clone(),
                source,
            };
            fs::create_dir_all(self.root.join(agent.as_str()))
                .await
                .map_err(write)?;
            // Write beside the target, then rename: a crash leaves the old file or the new one.
            let temporary = path.with_extension("age.tmp");
            fs::write(&temporary, bytes).await.map_err(write)?;
            fs::rename(&temporary, &path).await.map_err(write)
        })
    }

    fn write_version(
        &self,
        agent: AgentId,
        part: Part,
        version: u64,
        bytes: Vec<u8>,
    ) -> BoxFuture<'_, Result<(), StoreError>> {
        Box::pin(async move {
            let path = self.version_path(agent, part, version);
            let write = |source| StoreError::Write {
                path: path.clone(),
                source,
            };
            fs::create_dir_all(self.versions_dir(agent, part))
                .await
                .map_err(write)?;
            // Write beside, then link into place: a link never replaces an existing file, so two
            // writers racing on one version cannot overwrite each other.
            let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
            fs::write(&temporary, bytes).await.map_err(write)?;
            let linked = fs::hard_link(&temporary, &path).await;
            fs::remove_file(&temporary).await.map_err(write)?;
            match linked {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    Err(StoreError::VersionExists { version })
                }
                Err(source) => Err(write(source)),
            }
        })
    }

    fn read_version(
        &self,
        agent: AgentId,
        part: Part,
        version: u64,
    ) -> BoxFuture<'_, Result<Option<Vec<u8>>, StoreError>> {
        Box::pin(async move {
            let path = self.version_path(agent, part, version);
            match fs::read(&path).await {
                Ok(bytes) => Ok(Some(bytes)),
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
                Err(source) => Err(StoreError::Read { path, source }),
            }
        })
    }

    fn versions(&self, agent: AgentId, part: Part) -> BoxFuture<'_, Result<Vec<u64>, StoreError>> {
        Box::pin(async move {
            let path = self.versions_dir(agent, part);
            let read = |source| StoreError::Read {
                path: path.clone(),
                source,
            };
            let mut entries = match fs::read_dir(&path).await {
                Ok(entries) => entries,
                Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
                Err(source) => return Err(read(source)),
            };
            let mut versions = Vec::new();
            while let Some(entry) = entries.next_entry().await.map_err(read)? {
                let name = entry.file_name();
                // Only `<n>.age` is a version; a temporary file left by a crash is not.
                if let Some(version) = name
                    .to_str()
                    .and_then(|name| name.strip_suffix(".age"))
                    .and_then(|number| number.parse().ok())
                {
                    versions.push(version);
                }
            }
            versions.sort_unstable();
            Ok(versions)
        })
    }
}

/// Identity held in memory, for tests.
#[derive(Debug, Default)]
pub struct InMemoryIdentityStore {
    stored: Mutex<HashMap<(AgentId, Part), Vec<u8>>>,
    versions: Mutex<HashMap<(AgentId, Part, u64), Vec<u8>>>,
}

impl InMemoryIdentityStore {
    /// Every blob stored so far, so a test can check none holds plaintext.
    #[must_use]
    pub fn stored(&self) -> Vec<Vec<u8>> {
        let current = self.stored.lock().unwrap_or_else(PoisonError::into_inner);
        let versions = self.versions.lock().unwrap_or_else(PoisonError::into_inner);
        current.values().chain(versions.values()).cloned().collect()
    }
}

impl IdentityStore for InMemoryIdentityStore {
    fn read(
        &self,
        agent: AgentId,
        part: Part,
    ) -> BoxFuture<'_, Result<Option<Vec<u8>>, StoreError>> {
        let bytes = self
            .stored
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(agent, part))
            .cloned();
        Box::pin(async move { Ok(bytes) })
    }

    fn write(
        &self,
        agent: AgentId,
        part: Part,
        bytes: Vec<u8>,
    ) -> BoxFuture<'_, Result<(), StoreError>> {
        self.stored
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((agent, part), bytes);
        Box::pin(async { Ok(()) })
    }

    fn write_version(
        &self,
        agent: AgentId,
        part: Part,
        version: u64,
        bytes: Vec<u8>,
    ) -> BoxFuture<'_, Result<(), StoreError>> {
        let result = match self
            .versions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry((agent, part, version))
        {
            Entry::Occupied(_) => Err(StoreError::VersionExists { version }),
            Entry::Vacant(vacant) => {
                vacant.insert(bytes);
                Ok(())
            }
        };
        Box::pin(async move { result })
    }

    fn read_version(
        &self,
        agent: AgentId,
        part: Part,
        version: u64,
    ) -> BoxFuture<'_, Result<Option<Vec<u8>>, StoreError>> {
        let bytes = self
            .versions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(agent, part, version))
            .cloned();
        Box::pin(async move { Ok(bytes) })
    }

    fn versions(&self, agent: AgentId, part: Part) -> BoxFuture<'_, Result<Vec<u64>, StoreError>> {
        let mut kept: Vec<u64> = self
            .versions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .filter(|(owner, kept_part, _)| *owner == agent && *kept_part == part)
            .map(|&(_, _, version)| version)
            .collect();
        kept.sort_unstable();
        Box::pin(async move { Ok(kept) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn local_files_round_trip_and_keep_agents_apart() {
        let dir = tempfile::tempdir().unwrap();
        let store = LocalIdentityStore::new(dir.path());

        store
            .write(AgentId::Liet, Part::Core, b"liet".to_vec())
            .await
            .unwrap();
        store
            .write(AgentId::Duncan, Part::Core, b"duncan".to_vec())
            .await
            .unwrap();

        assert_eq!(
            store.read(AgentId::Liet, Part::Core).await.unwrap(),
            Some(b"liet".to_vec())
        );
        assert_eq!(
            store.read(AgentId::Duncan, Part::Core).await.unwrap(),
            Some(b"duncan".to_vec())
        );
        assert_eq!(store.read(AgentId::Liet, Part::Diary).await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_local_write_replaces_whole_and_leaves_no_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = LocalIdentityStore::new(dir.path());
        store
            .write(AgentId::Liet, Part::Core, b"old".to_vec())
            .await
            .unwrap();

        store
            .write(AgentId::Liet, Part::Core, b"new".to_vec())
            .await
            .unwrap();

        assert_eq!(
            store.read(AgentId::Liet, Part::Core).await.unwrap(),
            Some(b"new".to_vec())
        );
        let files: Vec<_> = std::fs::read_dir(dir.path().join("liet"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(files, vec!["core.age"]);
    }

    #[tokio::test]
    async fn in_memory_stores_what_it_is_given() {
        let store = InMemoryIdentityStore::default();
        assert_eq!(
            store.read(AgentId::Thufir, Part::Diary).await.unwrap(),
            None
        );

        store
            .write(AgentId::Thufir, Part::Diary, b"x".to_vec())
            .await
            .unwrap();

        assert_eq!(
            store.read(AgentId::Thufir, Part::Diary).await.unwrap(),
            Some(b"x".to_vec())
        );
    }

    #[tokio::test]
    async fn local_versions_round_trip_never_replace_and_ignore_strays() {
        let dir = tempfile::tempdir().unwrap();
        let store = LocalIdentityStore::new(dir.path());
        store
            .write_version(AgentId::Liet, Part::Core, 1, b"one".to_vec())
            .await
            .unwrap();
        store
            .write_version(AgentId::Liet, Part::Core, 2, b"two".to_vec())
            .await
            .unwrap();
        assert!(matches!(
            store
                .write_version(AgentId::Liet, Part::Core, 2, b"again".to_vec())
                .await,
            Err(StoreError::VersionExists { version: 2 })
        ));
        std::fs::write(dir.path().join("liet/core.versions/3.age.tmp"), b"stray").unwrap();

        assert_eq!(
            store.versions(AgentId::Liet, Part::Core).await.unwrap(),
            vec![1, 2]
        );
        assert_eq!(
            store
                .read_version(AgentId::Liet, Part::Core, 2)
                .await
                .unwrap(),
            Some(b"two".to_vec())
        );
        assert_eq!(
            store
                .read_version(AgentId::Liet, Part::Diary, 1)
                .await
                .unwrap(),
            None
        );
    }
}
