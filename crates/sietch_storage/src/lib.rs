//! Storage, a primitive. A [`StorageBackend`] only connects and disconnects; what a connection
//! offers is that backend's own interface: SQL for `DuckDB`, key-value for Valkey, KV and streams
//! for NATS. Reconciling data between daemons, when there is any, is the backend's job.

mod backend;
mod duckdb;
mod nats;
mod valkey;

pub use backend::{StorageBackend, StorageError};
pub use duckdb::{DuckDb, DuckDbConnection, Row, SqlValue, UnsupportedType};
pub use nats::{Change, Nats, NatsConnection, NatsKv};
pub use valkey::{Valkey, ValkeyConnection};
