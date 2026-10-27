use std::{
    collections::HashMap,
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
}

/// Identity held in memory, for tests.
#[derive(Debug, Default)]
pub struct InMemoryIdentityStore {
    stored: Mutex<HashMap<(AgentId, Part), Vec<u8>>>,
}

impl InMemoryIdentityStore {
    /// Every blob stored so far, so a test can check none holds plaintext.
    #[must_use]
    pub fn stored(&self) -> Vec<Vec<u8>> {
        self.stored
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .cloned()
            .collect()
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
}
