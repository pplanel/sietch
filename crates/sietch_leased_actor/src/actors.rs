//! Actor definitions and handle abstractions for LeaseD concurrent subsystems.

pub mod arbiter;
pub mod coordinator;
pub mod ipc;
pub mod watcher;

pub use arbiter::{ArbiterActor, ArbiterHandle};
pub use coordinator::{CoordinatorActor, CoordinatorHandle};
pub use ipc::{IpcHandle, IpcServerActor};
pub use watcher::{ProcessWatcherActor, WatcherHandle};
