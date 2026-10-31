//! The state object: one writer behind a channel, snapshots shared through an `Arc`.

use std::{collections::BTreeMap, future::Future, sync::Arc};

use serde::{Serialize, de::DeserializeOwned};
use tokio::sync::{mpsc, oneshot, watch};

use crate::{Durable, DurableError, Key};

/// How many writes may wait for the writer before a caller waits too.
const PENDING_WRITES: usize = 64;

/// The version of a value: every write gets one higher than any before it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version(pub(crate) u64);

/// What a write expects to find at its key; anything else is a conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expected {
    /// Nothing: the write creates the value.
    Absent,
    /// The value at this version: nobody wrote it since it was read.
    At(Version),
    /// Whatever is there.
    Any,
}

/// Why a state operation failed.
#[derive(Debug, thiserror::Error)]
pub enum StateError {
    /// The key did not hold what the write expected.
    #[error("{key} is not as the write expected")]
    Conflict {
        /// The key.
        key: Key,
    },
    /// A value could not be turned into, or read back from, its stored form.
    #[error("the value at {key} could not be encoded or decoded")]
    Codec {
        /// The key.
        key: Key,
        /// The cause.
        #[source]
        source: serde_json::Error,
    },
    /// The write could not be kept, so it was not applied.
    #[error("the write to {key} could not be kept")]
    Persist {
        /// The key.
        key: Key,
        /// The cause.
        #[source]
        source: DurableError,
    },
    /// The writer is gone, so the state can no longer change.
    #[error("the state's writer is gone")]
    Closed,
}

/// The runtime state. Cheap to clone; every clone shares the same writer and snapshots.
#[derive(Debug, Clone)]
pub struct State {
    writes: mpsc::Sender<Write>,
    snapshots: watch::Receiver<Arc<Snapshot>>,
}

/// The state at one moment. It never changes; a write makes a new one.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    entries: BTreeMap<Key, Entry>,
    last: u64,
}

#[derive(Debug, Clone)]
struct Entry {
    value: Arc<[u8]>,
    version: Version,
}

/// One entry of a snapshot, as it is shown to a person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EntryView {
    /// Where it sits.
    pub key: String,
    /// The version of the write that made it.
    pub version: u64,
    /// What it holds. Values are written as JSON, so it is shown as JSON; bytes that are not are
    /// shown as text.
    pub value: serde_json::Value,
}

/// A snapshot as it is shown to a person: for reading, never for logic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SnapshotView {
    /// The version of the last write.
    pub last: u64,
    /// The entries, in key order.
    pub entries: Vec<EntryView>,
}

impl Snapshot {
    /// This snapshot as it is shown: every entry with its key, version and value, in key order.
    #[must_use]
    pub fn view(&self) -> SnapshotView {
        let entries = self
            .entries
            .iter()
            .map(|(key, entry)| EntryView {
                key: key.as_str().to_owned(),
                version: entry.version.0,
                value: serde_json::from_slice(&entry.value).unwrap_or_else(|_| {
                    serde_json::Value::String(String::from_utf8_lossy(&entry.value).into_owned())
                }),
            })
            .collect();
        SnapshotView {
            last: self.last,
            entries,
        }
    }
}

struct Write {
    key: Key,
    value: Option<Vec<u8>>,
    expected: Expected,
    reply: oneshot::Sender<Result<Version, StateError>>,
}

impl State {
    /// An empty state, with its writer running on the current Tokio runtime until the last clone
    /// is dropped.
    ///
    /// # Panics
    /// Outside a Tokio runtime, as `tokio::spawn` does.
    #[must_use]
    pub fn start() -> Self {
        Self::spawn(Snapshot::default(), None)
    }

    /// The state kept in `durable`: what it holds is loaded, and from then on every write is
    /// kept there before it is seen. The writer runs on the current Tokio runtime.
    ///
    /// # Errors
    /// [`DurableError`] when what is kept cannot be loaded.
    ///
    /// # Panics
    /// Outside a Tokio runtime, as `tokio::spawn` does.
    pub async fn start_kept(durable: Arc<dyn Durable>) -> Result<Self, DurableError> {
        let loaded = durable.load().await?;
        let mut snapshot = Snapshot {
            last: loaded.last.0,
            ..Snapshot::default()
        };
        for stored in loaded.stored {
            snapshot.last = snapshot.last.max(stored.version.0);
            snapshot.entries.insert(
                stored.key,
                Entry {
                    value: Arc::from(stored.value),
                    version: stored.version,
                },
            );
        }
        Ok(Self::spawn(snapshot, Some(durable)))
    }

    fn spawn(snapshot: Snapshot, durable: Option<Arc<dyn Durable>>) -> Self {
        let (writes, pending) = mpsc::channel(PENDING_WRITES);
        let (publish, snapshots) = watch::channel(Arc::new(snapshot));
        tokio::spawn(write_all(pending, publish, durable));
        Self { writes, snapshots }
    }

    /// The current snapshot.
    #[must_use]
    pub fn snapshot(&self) -> Arc<Snapshot> {
        Arc::clone(&self.snapshots.borrow())
    }

    /// Count the current snapshot as seen, so [`Self::changed`] waits for the next one.
    pub fn mark_seen(&mut self) {
        self.snapshots.mark_unchanged();
    }

    /// Wait until the state changes after the last snapshot this handle saw.
    ///
    /// # Errors
    /// [`StateError::Closed`] when the writer is gone.
    pub async fn changed(&mut self) -> Result<(), StateError> {
        self.snapshots
            .changed()
            .await
            .map_err(|_| StateError::Closed)
    }

    /// Store `value` at `key` if the key holds what `expected` says; the new version.
    ///
    /// # Errors
    /// [`StateError::Conflict`] when it does not; [`StateError::Codec`] when `value` cannot be
    /// encoded; [`StateError::Closed`] when the writer is gone.
    pub fn put<T: Serialize>(
        &self,
        key: &Key,
        value: &T,
        expected: Expected,
    ) -> impl Future<Output = Result<Version, StateError>> + Send + '_ {
        // Encoded before the future, so it does not hold `value` and stays `Send` for any `T`.
        let encoded = serde_json::to_vec(value).map_err(|source| StateError::Codec {
            key: key.clone(),
            source,
        });
        let key = key.clone();
        async move { self.write(&key, Some(encoded?), expected).await }
    }

    /// Remove `key` if it holds what `expected` says; the version of the removal.
    ///
    /// # Errors
    /// [`StateError::Conflict`] when it does not; [`StateError::Closed`] when the writer is gone.
    pub async fn delete(&self, key: &Key, expected: Expected) -> Result<Version, StateError> {
        self.write(key, None, expected).await
    }

    async fn write(
        &self,
        key: &Key,
        value: Option<Vec<u8>>,
        expected: Expected,
    ) -> Result<Version, StateError> {
        let (reply, answer) = oneshot::channel();
        self.writes
            .send(Write {
                key: key.clone(),
                value,
                expected,
                reply,
            })
            .await
            .map_err(|_| StateError::Closed)?;
        answer.await.map_err(|_| StateError::Closed)?
    }
}

impl Snapshot {
    /// The value at `key` and its version, if any.
    ///
    /// # Errors
    /// [`StateError::Codec`] when the stored value is not a `T`.
    pub fn get<T: DeserializeOwned>(&self, key: &Key) -> Result<Option<(T, Version)>, StateError> {
        self.entries
            .get(key)
            .map(|entry| {
                serde_json::from_slice(&entry.value)
                    .map(|value| (value, entry.version))
                    .map_err(|source| StateError::Codec {
                        key: key.clone(),
                        source,
                    })
            })
            .transpose()
    }

    /// The keys at or under `prefix`, in order.
    pub fn keys_under<'a>(&'a self, prefix: &'a Key) -> impl Iterator<Item = &'a Key> + 'a {
        self.entries
            .range(prefix.clone()..)
            .map(|(key, _)| key)
            // Every key that starts with the prefix's text sorts together; of those, only the
            // ones on a segment boundary are under it.
            .take_while(move |key| key.as_str().starts_with(prefix.as_str()))
            .filter(move |key| key.is_under(prefix))
    }

    /// Apply one write, if `expected` holds: the next snapshot, or `None` when removing a key
    /// that is already absent changes nothing.
    fn apply(&self, write: &Write) -> Result<(Option<Self>, Version), StateError> {
        let current = self.entries.get(&write.key).map(|entry| entry.version);
        let holds = match write.expected {
            Expected::Any => true,
            Expected::Absent => current.is_none(),
            Expected::At(version) => current == Some(version),
        };
        if !holds {
            return Err(StateError::Conflict {
                key: write.key.clone(),
            });
        }
        if write.value.is_none() && current.is_none() {
            return Ok((None, Version(self.last)));
        }
        let mut next = self.clone();
        next.last += 1;
        let version = Version(next.last);
        match &write.value {
            Some(value) => {
                next.entries.insert(
                    write.key.clone(),
                    Entry {
                        value: Arc::from(value.as_slice()),
                        version,
                    },
                );
            }
            None => {
                next.entries.remove(&write.key);
            }
        }
        Ok((Some(next), version))
    }
}

/// The single writer: apply each write in arrival order, keep it when the state is kept, then
/// publish the new snapshot and answer.
async fn write_all(
    mut pending: mpsc::Receiver<Write>,
    publish: watch::Sender<Arc<Snapshot>>,
    durable: Option<Arc<dyn Durable>>,
) {
    while let Some(write) = pending.recv().await {
        let current = Arc::clone(&publish.borrow());
        let outcome = match current.apply(&write) {
            Ok((Some(next), version)) => {
                let kept = match &durable {
                    Some(durable) => durable
                        .save(&write.key, version, write.value.as_deref())
                        .await
                        .map_err(|source| StateError::Persist {
                            key: write.key.clone(),
                            source,
                        }),
                    None => Ok(()),
                };
                kept.map(|()| {
                    publish.send_replace(Arc::new(next));
                    version
                })
            }
            Ok((None, version)) => Ok(version),
            Err(error) => Err(error),
        };
        // The caller may have stopped waiting; the write stands either way.
        let _ = write.reply.send(outcome);
    }
}
