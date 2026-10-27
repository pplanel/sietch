//! What every storage backend is: something to connect to and disconnect from.

use std::{error::Error, future::Future};

/// A place where data is kept. Connecting yields [`Self::Connection`], the backend's own
/// interface.
pub trait StorageBackend: Send + Sync {
    /// What a connection to this backend offers.
    type Connection: Send;

    /// Open a connection.
    ///
    /// # Errors
    /// [`StorageError::Connect`] when the backend cannot be reached or opened.
    fn connect(&self) -> impl Future<Output = Result<Self::Connection, StorageError>> + Send;

    /// Close `connection`, flushing what the backend needs flushed.
    ///
    /// # Errors
    /// [`StorageError::Disconnect`] when the backend reports a failure on closing.
    fn disconnect(
        &self,
        connection: Self::Connection,
    ) -> impl Future<Output = Result<(), StorageError>> + Send;
}

/// Why a storage operation failed.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    /// The backend could not be reached or opened.
    #[error("could not connect to {backend}")]
    Connect {
        /// The backend.
        backend: &'static str,
        /// The cause.
        #[source]
        source: Box<dyn Error + Send + Sync>,
    },
    /// The backend failed on closing.
    #[error("could not disconnect from {backend}")]
    Disconnect {
        /// The backend.
        backend: &'static str,
        /// The cause.
        #[source]
        source: Box<dyn Error + Send + Sync>,
    },
    /// An operation on an open connection failed.
    #[error("{backend} refused the operation")]
    Operation {
        /// The backend.
        backend: &'static str,
        /// The cause.
        #[source]
        source: Box<dyn Error + Send + Sync>,
    },
    /// A write conditional on a revision found another one: someone wrote first.
    #[error("{key} changed since it was read")]
    Conflict {
        /// The key.
        key: String,
    },
}
