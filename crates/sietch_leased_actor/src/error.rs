//! Typed error types for the actor-based LeaseD architecture.

use thiserror::Error;

/// Root error enum for `sietch_leased_actor`.
#[derive(Debug, Error)]
pub enum ActorError {
    /// Invalid node identifier.
    #[error("invalid node identifier: {0}")]
    InvalidNodeId(String),

    /// Invalid configuration parameter.
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),

    /// Mailbox channel communication failure.
    #[error("actor mailbox error: {0}")]
    Mailbox(#[from] MailboxError),

    /// Arbiter consensus failure.
    #[error("arbiter consensus error: {0}")]
    Arbiter(#[from] ArbiterError),

    /// OS process monitoring failure.
    #[error("watcher error: {0}")]
    Watcher(#[from] WatcherError),

    /// IPC communication failure.
    #[error("IPC communication error: {0}")]
    Ipc(#[from] IpcError),

    /// Supervisor or actor lifecycle error.
    #[error("supervisor error: {0}")]
    Supervisor(String),
}

/// Errors occurring during actor mailbox message passing.
#[derive(Debug, Error)]
pub enum MailboxError {
    /// Target actor mailbox is full (backpressure exceeded).
    #[error("actor mailbox buffer full")]
    MailboxFull,

    /// Target actor was dropped or terminated unexpectedly.
    #[error("target actor terminated; channel closed")]
    ActorDisconnected,

    /// One-shot response channel was dropped before sending.
    #[error("responder dropped without returning a reply")]
    ResponseDropped,
}

/// Consensus errors from NATS JetStream.
#[derive(Debug, Error)]
pub enum ArbiterError {
    /// Cluster connection failed.
    #[error("NATS cluster unreachable: {0}")]
    ConnectionFailed(String),

    /// Lease is currently occupied by a competitor node.
    #[error("lease held by competing node '{holder}', expires at {expires_at:?}")]
    LeaseOccupied {
        /// Competing node ID.
        holder: String,
        /// Expiration timestamp in seconds.
        expires_at: u64,
    },

    /// Fencing validation failed (compare-and-swap rejection).
    #[error("fencing rejection: token mandate {mandate} or sequence {seq} refused")]
    FencingRefused {
        /// Rejected mandate.
        mandate: u64,
        /// Rejected sequence.
        seq: u64,
    },

    /// Protocol or stream storage error.
    #[error("storage protocol error: {0}")]
    Storage(String),
}

/// OS-level process watching errors.
#[derive(Debug, Error)]
pub enum WatcherError {
    /// Process ID not found.
    #[error("process with PID {0} not found")]
    ProcessNotFound(u32),

    /// Kernel filter configuration error (kqueue/kevent).
    #[error("kernel filter error: {0}")]
    FilterError(String),

    /// Access denied.
    #[error("permission denied monitoring PID {0}")]
    PermissionDenied(u32),
}

/// Local IPC errors.
#[derive(Debug, Error)]
pub enum IpcError {
    /// Domain socket binding or listening failure.
    #[error("socket bind failure: {0}")]
    BindError(String),

    /// Framing or message format violation.
    #[error("framing error: {0}")]
    FramingError(String),

    /// Client connection aborted.
    #[error("daemon disconnected")]
    Disconnected,
}
