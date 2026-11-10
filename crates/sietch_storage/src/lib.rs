//! Storage, a primitive. A [`StorageBackend`] only connects and disconnects; what a connection
//! offers is that backend's own interface: SQL for `DuckDB`, key-value for Valkey, KV and streams
//! for NATS. Reconciling data between daemons, when there is any, is the backend's job.
//!
//! The trait and [`StorageError`] are always there; each backend is behind its own feature
//! (`duckdb`, `valkey`, `nats`), so only what is used is built.

mod backend;
#[cfg(feature = "duckdb")]
mod duckdb;
#[cfg(feature = "nats")]
mod nats;
#[cfg(feature = "valkey")]
mod valkey;

pub use backend::{StorageBackend, StorageError};
#[cfg(feature = "duckdb")]
pub use duckdb::{DuckDb, DuckDbConnection, Row, SqlValue, UnsupportedType};
#[cfg(feature = "nats")]
pub use nats::{Change, Nats, NatsConnection, NatsKv};
#[cfg(feature = "valkey")]
pub use valkey::{Valkey, ValkeyConnection};
