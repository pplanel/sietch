//! The runtime state: the state of every running service, which the services also use to reach
//! each other. It is an object in memory. Writes go through a channel to a single writer, each
//! conditional on a version; reads take the current snapshot through an `Arc`, without the
//! channel, and can wait for the next one.

mod durable;
mod key;
mod state;

#[cfg(feature = "duckdb")]
pub use durable::DuckDbDurable;
pub use durable::{Durable, DurableError, InMemoryDurable, Loaded, Stored};
pub use key::{Key, KeyError};
pub use state::{EntryView, Expected, Snapshot, SnapshotView, State, StateError, Version};
