//! Value types, identifiers, and configuration for actor-based LeaseD.

use std::fmt;
use std::time::Duration;
use sietch_common::Timestamp;

/// Unique cluster node identifier.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(String);

impl NodeId {
    /// Validates and constructs a node identifier.
    ///
    /// # Errors
    /// Returns [`crate::error::ActorError::InvalidNodeId`] if the ID is empty.
    pub fn new(id: impl Into<String>) -> Result<Self, crate::error::ActorError> {
        todo!()
    }

    /// Returns the string slice.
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

/// Monotonically incrementing mandate generation counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mandate(u64);

impl Mandate {
    /// Constructs a mandate with an initial value.
    #[must_use]
    pub const fn new(val: u64) -> Self {
        todo!()
    }

    /// Computes the subsequent mandate.
    #[must_use]
    pub const fn next(self) -> Self {
        todo!()
    }

    /// Returns the numeric value.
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

/// Fencing token passed across runtime storage writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FencingToken {
    /// The active mandate under which the write is fenced.
    pub mandate: Mandate,
    /// The JetStream raft sequence number at lease grant time.
    pub lease_sequence: u64,
}

impl FencingToken {
    /// Creates a new fencing token.
    #[must_use]
    pub const fn new(mandate: Mandate, lease_sequence: u64) -> Self {
        todo!()
    }
}

/// Current role held by the daemon replica.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// Cluster principal executing tasks and tools.
    Principal,
    /// Hot standby follower observing the cluster lease.
    Follower,
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!()
    }
}

/// Heartbeat message delivered by local daemon over IPC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeartbeatPayload {
    /// Sequence counter from daemon.
    pub sequence: u64,
    /// Timestamp when emitted.
    pub timestamp: Timestamp,
    /// Internal daemon health status.
    pub is_healthy: bool,
}

/// Process exit classification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessTermination {
    /// Graceful exit with code.
    Exited(i32),
    /// Killed by OS signal (e.g. SIGKILL).
    Signaled(i32),
    /// Process disappeared unexpectedly.
    Lost,
}

/// Configuration settings for the actor supervisor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorLeaseConfig {
    /// Node identifier.
    pub node_id: NodeId,
    /// JetStream lease TTL duration.
    pub lease_ttl: Duration,
    /// Expected interval between daemon heartbeats.
    pub heartbeat_interval: Duration,
    /// Grace period before considering a silent daemon hung.
    pub heartbeat_grace_period: Duration,
    /// Channel buffer capacity for actor mailboxes.
    pub mailbox_capacity: usize,
}

impl ActorLeaseConfig {
    /// Validates the configuration.
    ///
    /// # Errors
    /// Returns [`crate::error::ActorError::InvalidConfig`] if configuration values are invalid.
    pub fn validate(&self) -> Result<(), crate::error::ActorError> {
        todo!()
    }
}
