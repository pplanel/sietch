//! Inbound events and outbound side-effect actions for the reactive pipeline.

use std::time::Duration;
use sietch_common::Timestamp;
use crate::types::{
    DaemonHeartbeat, FencingToken, Mandate, NodeId, ProcessTermination, Role,
};

/// Unified inbound events feeding into the state reducer stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboundEvent {
    /// Heartbeat signal received from local daemon over IPC.
    DaemonHeartbeatReceived(DaemonHeartbeat),

    /// Process lifecycle event from OS kernel (kqueue/EVFILT_PROC).
    ProcessTerminated {
        pid: u32,
        termination: ProcessTermination,
    },

    /// Lease granted to local node by NATS JetStream Raft cluster.
    ClusterLeaseGranted {
        mandate: Mandate,
        sequence: u64,
        expires_at: Timestamp,
    },

    /// Lease renewed in NATS JetStream.
    ClusterLeaseRenewed {
        mandate: Mandate,
        expires_at: Timestamp,
    },

    /// Lease revoked or claimed by competitor node in NATS JetStream.
    ClusterLeaseLost {
        new_leader: Option<NodeId>,
        reason: String,
    },

    /// Connectivity to NATS JetStream interrupted.
    ClusterPartitionDetected,

    /// Periodic time tick for liveness and timeout evaluation.
    ClockTick(Timestamp),
}

/// Outbound side-effect actions yielded by the pure state reducer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutboundAction {
    /// Dispatches an asynchronous lease acquisition request to NATS JetStream.
    RequestLeaseAcquisition {
        node: NodeId,
        ttl: Duration,
    },

    /// Dispatches a lease renewal request to NATS JetStream.
    RequestLeaseRenewal {
        token: FencingToken,
        ttl: Duration,
    },

    /// Fast-releases the lease in NATS JetStream (on daemon death or step-down).
    FastReleaseLease {
        token: FencingToken,
    },

    /// Broadcasts an updated role and mandate view to the local daemon over IPC.
    BroadcastRoleToDaemon {
        role: Role,
        mandate: Option<Mandate>,
    },

    /// Sends an emergency halt command to the daemon over IPC to stop writes.
    SendHaltToDaemon {
        reason: String,
    },

    /// Emits a structured audit transition record to the observability ledger.
    EmitAuditLog {
        previous_revision: u64,
        new_revision: u64,
        description: String,
        timestamp: Timestamp,
    },
}
