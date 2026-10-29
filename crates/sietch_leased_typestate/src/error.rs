//! Typed error hierarchies for `sietch_leased_typestate`.

use std::time::Duration;
use thiserror::Error;

/// Root error type for LeaseD operations.
#[derive(Debug, Error)]
pub enum LeaseError {
    /// Invalid node identifier provided.
    #[error("invalid node identifier: {0}")]
    InvalidNodeId(String),

    /// Invalid configuration parameters.
    #[error("invalid lease configuration: {0}")]
    InvalidConfig(String),

    /// Protocol error during state transition.
    #[error("protocol state transition error: {0}")]
    Protocol(#[from] ProtocolError),

    /// Distributed arbiter error.
    #[error("cluster arbiter error: {0}")]
    Arbiter(#[from] ArbiterError),

    /// Process supervision error.
    #[error("process supervisor error: {0}")]
    Supervisor(#[from] SupervisorError),

    /// Local IPC communication error.
    #[error("local IPC error: {0}")]
    Ipc(#[from] IpcError),
}

/// Errors occurring during typestate transitions and invariant enforcement.
#[derive(Debug, Error)]
pub enum ProtocolError {
    /// Action not permitted in current state.
    #[error("invalid transition attempted from state '{0}'")]
    IllegalTransition(&'static str),

    /// Local daemon failed to produce heartbeats within the grace period.
    #[error("heartbeat timed out after {0:?}")]
    HeartbeatTimeout(Duration),

    /// Mandate monotonicity violated.
    #[error("mandate monotonicity violated: attempted {attempted:?}, current {current:?}")]
    MandateMonotonicityViolated {
        /// Mandate attempted to be applied.
        attempted: u64,
        /// Current recognized mandate.
        current: u64,
    },

    /// Fast release failed during daemon termination.
    #[error("failed to execute fast lease release: {0}")]
    FastReleaseFailed(String),
}

/// Errors originating from cluster consensus (NATS JetStream).
#[derive(Debug, Error)]
pub enum ArbiterError {
    /// Connection to NATS cluster failed or timed out.
    #[error("failed to connect to NATS cluster: {0}")]
    ClusterUnavailable(String),

    /// Lease is currently held by a live competitor node.
    #[error("lease held by node '{node}', expires at {expires_at:?}")]
    LeaseHeldByOther {
        /// Competing node holding lease.
        node: String,
        /// Expiration timestamp.
        expires_at: u64,
    },

    /// Fencing validation failed (atomic compare-and-swap violation).
    #[error("fencing violation: mandate {mandate} or epoch {epoch} rejected")]
    FencingViolation {
        /// Mandate that was rejected.
        mandate: u64,
        /// Epoch rejected.
        epoch: u64,
    },

    /// JetStream stream or KV bucket error.
    #[error("jetstream storage error: {0}")]
    Storage(String),
}

/// Errors originating from OS process watcher (kqueue/waitpid).
#[derive(Debug, Error)]
pub enum SupervisorError {
    /// Target daemon process does not exist or has already exited.
    #[error("daemon process PID {0} not found")]
    ProcessNotFound(u32),

    /// Failed to register kernel event filter (e.g. `kevent` / `kqueue`).
    #[error("kernel event registration failed: {0}")]
    KernelFilterError(String),

    /// Permission denied inspecting process.
    #[error("permission denied monitoring PID {0}")]
    PermissionDenied(u32),
}

/// Errors originating from local Unix domain socket IPC.
#[derive(Debug, Error)]
pub enum IpcError {
    /// Failed to bind or connect to domain socket.
    #[error("IPC socket bind/connect failed: {0}")]
    SocketError(String),

    /// Serialization or framing failure.
    #[error("IPC framing error: {0}")]
    Framing(String),

    /// Timeout awaiting daemon response.
    #[error("IPC request timed out")]
    Timeout,

    /// Daemon closed connection prematurely.
    #[error("daemon disconnected from IPC socket")]
    Disconnected,
}
