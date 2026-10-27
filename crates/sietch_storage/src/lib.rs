//! Storage, a primitive. A [`StorageBackend`] only connects and disconnects; what a connection
//! offers is that backend's own interface: SQL for `DuckDB`, key-value for Valkey, KV and streams
//! for NATS. Reconciling data between daemons, when there is any, is the backend's job.

mod backend;
mod duckdb;

pub use backend::{StorageBackend, StorageError};
pub use duckdb::{DuckDb, DuckDbConnection, Row, SqlValue, UnsupportedType};
