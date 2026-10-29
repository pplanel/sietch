//! Strongly typed message definitions exchanged across actor mailboxes.

use std::time::Duration;
use tokio::sync::oneshot;
use sietch_common::Timestamp;
use crate::error::{ArbiterError, WatcherError};
use crate::types::{FencingToken, HeartbeatPayload, Mandate, NodeId, ProcessTermination, Role};

/// Type alias for the cluster leader query response payload.
pub type ClusterLeaderQueryResponse = Result<Option<(NodeId, Mandate, Timestamp)>, ArbiterError>;

/// Inbound commands routed to the JetStream arbiter actor.
#[derive(Debug)]
pub enum ArbiterCommand {
    /// Attempts to acquire the cluster lease with compare-and-swap semantics.
    Acquire {
        node: NodeId,
        ttl: Duration,
        responder: oneshot::Sender<Result<(Mandate, u64, Timestamp), ArbiterError>>,
    },
    /// Renews an active lease in JetStream Raft log.
    Renew {
        token: FencingToken,
        ttl: Duration,
        responder: oneshot::Sender<Result<Timestamp, ArbiterError>>,
    },
    /// Executes fast revocation of the cluster lease (on daemon death or shutdown).
    Release {
        token: FencingToken,
        responder: oneshot::Sender<Result<(), ArbiterError>>,
    },
    /// Queries the currently recognized cluster leader and mandate.
    QueryCurrent {
        responder: oneshot::Sender<ClusterLeaderQueryResponse>,
    },
}

/// Outbound consensus events emitted by the arbiter actor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArbiterEvent {
    /// Cluster lease was granted to local node; mandate incremented.
    LeaseAcquired { mandate: Mandate, sequence: u64, expires_at: Timestamp },
    /// Cluster lease was renewed successfully.
    LeaseRenewed { mandate: Mandate, expires_at: Timestamp },
    /// Cluster lease was refused or superseded by another node.
    LeaseLost { reason: String },
    /// NATS JetStream connectivity lost (cluster partition).
    ConnectionLost,
}

/// Inbound commands routed to the OS process watcher actor.
#[derive(Debug)]
pub enum WatcherCommand {
    /// Attaches kernel event monitoring to the specified process ID.
    Attach {
        pid: u32,
        responder: oneshot::Sender<Result<(), WatcherError>>,
    },
    /// Checks immediate process liveness.
    CheckAlive {
        responder: oneshot::Sender<bool>,
    },
}

/// Outbound process lifecycle signals emitted by the watcher actor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatcherSignal {
    /// Local daemon process terminated or was killed.
    ProcessTerminated {
        pid: u32,
        termination: ProcessTermination,
    },
}

/// Inbound commands routed to the Unix domain socket IPC actor.
#[derive(Debug)]
pub enum IpcCommand {
    /// Broadcasts an updated role and mandate view to the daemon.
    BroadcastRole {
        role: Role,
        mandate: Option<Mandate>,
    },
    /// Transmits an emergency halt instruction ordering daemon to cease writes.
    EmergencyHalt {
        reason: String,
    },
}

/// Outbound events emitted by the IPC actor upon receiving traffic from the daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcEvent {
    /// Heartbeat received from the daemon.
    HeartbeatReceived(HeartbeatPayload),
    /// Daemon connected to the IPC socket.
    DaemonConnected,
    /// Daemon disconnected from the IPC socket.
    DaemonDisconnected,
    /// Daemon voluntarily requested graceful relinquishment of leadership.
    GracefulRelinquishRequested,
}

/// Messages routed to the central coordinator actor orchestrating the sub-actors.
#[derive(Debug)]
pub enum CoordinatorMessage {
    /// Signal from watcher that local daemon process died.
    ProcessDied(WatcherSignal),
    /// Heartbeat arrived from IPC server.
    Heartbeat(IpcEvent),
    /// Event from cluster arbiter.
    Arbiter(ArbiterEvent),
    /// Periodic tick for evaluating heartbeat timeout or renewal schedules.
    TimerTick,
}
