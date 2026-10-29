//! Domain identifiers, value types, and invariants for typestate-driven LeaseD.

use std::fmt;
use std::time::Duration;
use sietch_common::Timestamp;

/// Unique identifier for a physical or virtual machine running a Sietch node (e.g. VPS, Mac-1).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(String);

impl NodeId {
    /// Creates a validated node identifier.
    ///
    /// # Errors
    /// Returns [`crate::error::LeaseError::InvalidNodeId`] if the identifier is empty.
    pub fn new(id: impl Into<String>) -> Result<Self, crate::error::LeaseError> {
        todo!()
    }

    /// Returns a string slice of the node identifier.
    #[must_use]
    pub fn as_str(&self) -> &str {
        todo!()
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!()
    }
}

/// Strictly monotonically increasing mandate counter (epoch).
///
/// In accordance with ADR 0008 and ADR 0009, each time a principal acquires
/// or re-acquires leadership, a strictly higher mandate is issued.
/// Storage engines use this counter to fence out delayed writes from
/// former principals that may have hung or been partitioned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mandate(u64);

impl Mandate {
    /// Creates a new mandate with an initial value.
    #[must_use]
    pub const fn new(value: u64) -> Self {
        todo!()
    }

    /// Computes the next monotonic mandate.
    #[must_use]
    pub const fn next(self) -> Self {
        todo!()
    }

    /// Returns the raw numeric mandate.
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        todo!()
    }
}

impl fmt::Display for Mandate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!()
    }
}

/// Fencing token carried across all state-store mutations to atomically reject zombie writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FencingToken {
    /// The mandate under which the write is permitted.
    pub mandate: Mandate,
    /// The raft stream sequence/epoch in NATS JetStream when the lease was granted.
    pub lease_epoch: u64,
}

impl FencingToken {
    /// Creates a new fencing token.
    #[must_use]
    pub const fn new(mandate: Mandate, lease_epoch: u64) -> Self {
        todo!()
    }

    /// Verifies whether this fencing token dominates another token.
    #[must_use]
    pub fn dominates(&self, other: &Self) -> bool {
        todo!()
    }
}

/// Role of a Sietch daemon replica within the cluster.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// The single active leader executing queries, tools, and holding state.
    Principal,
    /// Hot standby replica maintaining synchronization and monitoring the lease.
    Follower,
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!()
    }
}

/// Heartbeat payload delivered from the local daemon over the IPC socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DaemonHeartbeat {
    /// Sequence number of the heartbeat for replay detection.
    pub sequence: u64,
    /// Monotonic timestamp when the heartbeat was emitted by the daemon.
    pub sent_at: Timestamp,
    /// Memory or health status flag reported by daemon runtime kernel.
    pub healthy: bool,
}

impl DaemonHeartbeat {
    /// Constructs a new heartbeat.
    #[must_use]
    pub fn new(sequence: u64, sent_at: Timestamp, healthy: bool) -> Self {
        todo!()
    }
}

/// Configuration parameters governing lease durations, TTLs, and timeouts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaseConfig {
    /// Identifier of the local node.
    pub node_id: NodeId,
    /// Time-to-live for the lease in NATS JetStream.
    pub lease_ttl: Duration,
    /// Expected interval between local daemon heartbeats.
    pub heartbeat_interval: Duration,
    /// Maximum duration without a heartbeat before stepping down.
    pub heartbeat_grace_period: Duration,
    /// Cluster consensus stream name in JetStream.
    pub stream_name: String,
}

impl LeaseConfig {
    /// Validates the lease configuration parameters.
    ///
    /// # Errors
    /// Returns [`crate::error::LeaseError::InvalidConfig`] if durations are invalid or zero.
    pub fn validate(&self) -> Result<(), crate::error::LeaseError> {
        todo!()
    }
}
