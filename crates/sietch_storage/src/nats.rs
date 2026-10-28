//! NATS `JetStream`: key-value buckets with revisions and watches, reconciled between daemons by
//! the cluster (ADR 0009). The only place the `async-nats` crate appears.

use std::net::SocketAddr;

use async_nats::jetstream::{
    self,
    kv::{self, CreateErrorKind, Operation, Store, UpdateErrorKind},
};
use futures::{StreamExt as _, stream::BoxStream};

use crate::{StorageBackend, StorageError};

const BACKEND: &str = "nats";

/// A NATS server (or cluster) with `JetStream`.
#[derive(Debug, Clone)]
pub struct Nats {
    address: SocketAddr,
}

impl Nats {
    /// The server at `address`.
    #[must_use]
    pub const fn new(address: SocketAddr) -> Self {
        Self { address }
    }
}

/// An open connection to NATS: it opens key-value buckets.
#[derive(Clone)]
pub struct NatsConnection {
    client: async_nats::Client,
    jetstream: jetstream::Context,
}

impl std::fmt::Debug for NatsConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NatsConnection").finish_non_exhaustive()
    }
}

/// A key-value bucket. Every write gets a revision, higher than any before it in the bucket.
#[derive(Clone)]
pub struct NatsKv {
    store: Store,
}

impl std::fmt::Debug for NatsKv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NatsKv").finish_non_exhaustive()
    }
}

/// A change seen by a watch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// `key` now holds `value`, at `revision`.
    Put {
        /// The key.
        key: String,
        /// Its new value.
        value: Vec<u8>,
        /// The revision of this write.
        revision: u64,
    },
    /// `key` was deleted, at `revision`.
    Deleted {
        /// The key.
        key: String,
        /// The revision of the deletion.
        revision: u64,
    },
}

impl StorageBackend for Nats {
    type Connection = NatsConnection;

    async fn connect(&self) -> Result<NatsConnection, StorageError> {
        let client = async_nats::connect(self.address.to_string())
            .await
            .map_err(|source| StorageError::Connect {
                backend: BACKEND,
                source: Box::new(source),
            })?;
        let jetstream = jetstream::new(client.clone());
        Ok(NatsConnection { client, jetstream })
    }

    async fn disconnect(&self, connection: NatsConnection) -> Result<(), StorageError> {
        connection
            .client
            .drain()
            .await
            .map_err(|source| StorageError::Disconnect {
                backend: BACKEND,
                source: Box::new(source),
            })
    }
}

impl NatsConnection {
    /// The bucket `name`, created if it does not exist yet.
    ///
    /// # Errors
    /// [`StorageError::Operation`] when `JetStream` refuses to open or create it.
    pub async fn kv(&self, name: &str) -> Result<NatsKv, StorageError> {
        // Creating a bucket that exists with the same configuration returns it, so one call opens
        // or creates it, and every failure is a real one.
        let store = self
            .jetstream
            .create_key_value(kv::Config {
                bucket: name.to_owned(),
                ..kv::Config::default()
            })
            .await
            .map_err(operation)?;
        Ok(NatsKv { store })
    }
}

impl NatsKv {
    /// The value at `key` and its revision, if any.
    ///
    /// # Errors
    /// [`StorageError::Operation`] when `JetStream` refuses the read.
    pub async fn get(&self, key: &str) -> Result<Option<(Vec<u8>, u64)>, StorageError> {
        let entry = self.store.entry(key).await.map_err(operation)?;
        Ok(entry.and_then(|entry| match entry.operation {
            Operation::Put => Some((entry.value.to_vec(), entry.revision)),
            Operation::Delete | Operation::Purge => None,
        }))
    }

    /// Set `key` to `value` whatever was there; the new revision.
    ///
    /// # Errors
    /// [`StorageError::Operation`] when `JetStream` refuses the write.
    pub async fn put(&self, key: &str, value: Vec<u8>) -> Result<u64, StorageError> {
        self.store.put(key, value.into()).await.map_err(operation)
    }

    /// Set `key` to `value` only if it holds nothing; the new revision.
    ///
    /// # Errors
    /// [`StorageError::Conflict`] when `key` already holds a value; [`StorageError::Operation`]
    /// when `JetStream` refuses the write.
    pub async fn create(&self, key: &str, value: Vec<u8>) -> Result<u64, StorageError> {
        self.store
            .create(key, value.into())
            .await
            .map_err(|error| match error.kind() {
                CreateErrorKind::AlreadyExists => conflict(key),
                _ => operation(error),
            })
    }

    /// Set `key` to `value` only if its revision is still `expected`; the new revision.
    ///
    /// # Errors
    /// [`StorageError::Conflict`] when someone wrote `key` since `expected`;
    /// [`StorageError::Operation`] when `JetStream` refuses the write.
    pub async fn update(
        &self,
        key: &str,
        value: Vec<u8>,
        expected: u64,
    ) -> Result<u64, StorageError> {
        self.store
            .update(key, value.into(), expected)
            .await
            .map_err(|error| match error.kind() {
                UpdateErrorKind::WrongLastRevision => conflict(key),
                _ => operation(error),
            })
    }

    /// Delete `key`.
    ///
    /// # Errors
    /// [`StorageError::Operation`] when `JetStream` refuses the deletion.
    pub async fn delete(&self, key: &str) -> Result<(), StorageError> {
        self.store.delete(key).await.map_err(operation)
    }

    /// The changes, from now on, to the keys matching `pattern` (`>` matches the rest of a key,
    /// `*` one token between dots).
    ///
    /// # Errors
    /// [`StorageError::Operation`] when `JetStream` refuses the watch, or when a change cannot be
    /// read.
    pub async fn watch(
        &self,
        pattern: &str,
    ) -> Result<BoxStream<'static, Result<Change, StorageError>>, StorageError> {
        let watch = self.store.watch(pattern).await.map_err(operation)?;
        Ok(watch
            .map(|entry| {
                let entry = entry.map_err(operation)?;
                Ok(match entry.operation {
                    Operation::Put => Change::Put {
                        key: entry.key,
                        value: entry.value.to_vec(),
                        revision: entry.revision,
                    },
                    Operation::Delete | Operation::Purge => Change::Deleted {
                        key: entry.key,
                        revision: entry.revision,
                    },
                })
            })
            .boxed())
    }
}

fn operation(source: impl std::error::Error + Send + Sync + 'static) -> StorageError {
    StorageError::Operation {
        backend: BACKEND,
        source: Box::new(source),
    }
}

fn conflict(key: &str) -> StorageError {
    StorageError::Conflict {
        key: key.to_owned(),
    }
}
