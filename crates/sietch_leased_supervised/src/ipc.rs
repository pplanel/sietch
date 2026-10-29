//! The local socket through which the daemon asks `LeaseD` for its role and proves it is alive.

use std::future::Future;

use crate::arbiter::Mandate;

/// The function a daemon serves at a given moment (GLOSSARY: role).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Holds the lease; the only daemon that decides and writes.
    Principal,
    /// Does not hold the lease; keeps reading the runtime state (hot standby).
    Follower,
}

/// What the daemon sees: its role and, when principal, the mandate it must put on every write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoleView {
    /// The role now.
    pub role: Role,
    /// The mandate, present exactly when `role` is [`Role::Principal`].
    pub mandate: Option<Mandate>,
}

/// A watchable stream of [`RoleView`]s. The first call to [`RoleWatch::changed`] yields the
/// current view at once; later calls resolve on each change.
pub trait RoleWatch: Send {
    /// Wait for the next view.
    ///
    /// # Errors
    /// [`IpcError::Closed`] when `LeaseD` is gone: the daemon must treat itself as a follower and
    /// stop writing.
    fn changed(&mut self) -> impl Future<Output = Result<RoleView, IpcError>> + Send;
}

/// The daemon-facing end of the IPC, served by `LeaseD` on the socketpair the child inherits.
pub trait IpcServer: Send {
    /// The watch handed to each connection.
    type Watch: RoleWatch;

    /// Wait for the next heartbeat from the daemon.
    ///
    /// # Errors
    /// [`IpcError::Closed`] when the daemon closed the socket.
    fn heartbeat(&mut self) -> impl Future<Output = Result<(), IpcError>> + Send;

    /// Publish a new role to every watcher.
    ///
    /// # Errors
    /// [`IpcError::Closed`] when no one is listening any more.
    fn publish(&mut self, view: RoleView) -> impl Future<Output = Result<(), IpcError>> + Send;

    /// A watch on the role, for a new connection.
    fn watch(&self) -> Self::Watch;
}

/// Lets the renewal loop ask "did a heartbeat arrive since I last renewed?". Renewal happens
/// only while this says yes, so a hung daemon cannot keep the lease.
pub trait HeartbeatGate: Send {
    /// Consume the "alive" mark set by a heartbeat; `false` when none arrived.
    fn take_alive(&mut self) -> bool;
}

/// Why an IPC operation failed.
#[derive(Debug, thiserror::Error)]
pub enum IpcError {
    /// The other end closed the socket.
    #[error("the ipc socket is closed")]
    Closed,
    /// Reading or writing the socket failed.
    #[error("ipc i/o failed")]
    Io(#[source] std::io::Error),
}
