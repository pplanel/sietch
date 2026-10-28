//! Valkey: key-value over the Redis protocol. The only place the `redis` crate appears.

use std::net::SocketAddr;

use redis::{AsyncCommands as _, aio::MultiplexedConnection};

use crate::{StorageBackend, StorageError};

const BACKEND: &str = "valkey";

/// A Valkey server.
#[derive(Debug, Clone)]
pub struct Valkey {
    address: SocketAddr,
}

impl Valkey {
    /// The server at `address`.
    #[must_use]
    pub const fn new(address: SocketAddr) -> Self {
        Self { address }
    }
}

/// An open connection to Valkey: it gets, sets and deletes keys. Cheap to clone; clones share one
/// multiplexed connection.
#[derive(Clone)]
pub struct ValkeyConnection {
    connection: MultiplexedConnection,
}

impl std::fmt::Debug for ValkeyConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ValkeyConnection").finish_non_exhaustive()
    }
}

impl StorageBackend for Valkey {
    type Connection = ValkeyConnection;

    async fn connect(&self) -> Result<ValkeyConnection, StorageError> {
        let connect = |source: redis::RedisError| StorageError::Connect {
            backend: BACKEND,
            source: Box::new(source),
        };
        let client = redis::Client::open(format!("redis://{}/", self.address)).map_err(connect)?;
        let connection = client
            .get_multiplexed_async_connection()
            .await
            .map_err(connect)?;
        Ok(ValkeyConnection { connection })
    }

    fn disconnect(
        &self,
        connection: ValkeyConnection,
    ) -> impl Future<Output = Result<(), StorageError>> + Send {
        // A multiplexed connection closes when its last clone is dropped.
        drop(connection);
        std::future::ready(Ok(()))
    }
}

impl ValkeyConnection {
    /// The value at `key`, if any.
    ///
    /// # Errors
    /// [`StorageError::Operation`] when Valkey refuses the command.
    pub async fn get(&self, key: &str) -> Result<Option<Vec<u8>>, StorageError> {
        self.connection.clone().get(key).await.map_err(operation)
    }

    /// Set `key` to `value`, replacing what was there.
    ///
    /// # Errors
    /// [`StorageError::Operation`] when Valkey refuses the command.
    pub async fn set(&self, key: &str, value: Vec<u8>) -> Result<(), StorageError> {
        self.connection
            .clone()
            .set::<_, _, ()>(key, value)
            .await
            .map_err(operation)
    }

    /// Delete `key`; whether it existed.
    ///
    /// # Errors
    /// [`StorageError::Operation`] when Valkey refuses the command.
    pub async fn delete(&self, key: &str) -> Result<bool, StorageError> {
        let deleted: u64 = self.connection.clone().del(key).await.map_err(operation)?;
        Ok(deleted > 0)
    }
}

fn operation(source: redis::RedisError) -> StorageError {
    StorageError::Operation {
        backend: BACKEND,
        source: Box::new(source),
    }
}
