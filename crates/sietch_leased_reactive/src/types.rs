//! Value types, identifiers, and immutable state snapshots for reactive LeaseD.

use std::fmt;
use std::time::Duration;
use sietch_common::Timestamp;

/// Cluster node identifier.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(String);

impl NodeId {
    /// Validates and constructs a node identifier.
    ///
    /// # Errors
    /// Returns [`crate::error::ReactiveError::InvalidNodeId`] if empty.
    pub fn new(id: impl Into<String>) -> Result<Self, crate::error::ReactiveError> {
        todo!()
    }

    /// Returns the string representation.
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

/// Monotonically incrementing mandate counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mandate(u64);

impl Mandate {
    /// Constructs a mandate.
    #[must_use]
    pub const fn new(val: u64) -> Self {
        todo!()
    }

    /// Increments to the next mandate.
    #[must_use]
    pub const fn next(self) -> Self {
        todo!()
    }

    /// Returns the raw integer value.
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

/// Fencing token carried across all mutations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FencingToken {
    /// Active mandate epoch.
    pub mandate: Mandate,
    /// NATS JetStream stream revision.
    pub stream_sequence: u64,
}

impl FencingToken {
    /// Constructs a fencing token.
    #[must_use]
    pub const fn new(mandate: Mandate, stream_sequence: u64) -> Self {
        todo!()
    }
}

/// Role of the daemon replica.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// Cluster principal executing commands.
    Principal,
    /// Standby follower monitoring cluster state.
    Follower,
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!()
    }
}

/// Process exit reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessTermination {
    /// Process exited with status code.
    Exited(i32),
    /// Process was killed by OS signal (e.g. SIGKILL).
    Signaled(i32),
    /// Process disappeared.
    Disappeared,
}

/// Heartbeat emitted by local daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DaemonHeartbeat {
    /// Sequence number.
    pub sequence: u64,
    /// Timestamp when emitted.
    pub sent_at: Timestamp,
    /// Healthy flag.
    pub is_healthy: bool,
}

/// Immutable snapshot representing the complete consensus and operational state of LeaseD.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaseSnapshot {
    /// Active operational role.
    pub role: Role,
    /// Currently held mandate, if any.
    pub mandate: Option<Mandate>,
    /// Active fencing token, if principal.
    pub fencing: Option<FencingToken>,
    /// Deadline when current lease expires.
    pub lease_expires_at: Option<Timestamp>,
    /// Last received daemon heartbeat.
    pub last_heartbeat_at: Option<Timestamp>,
    /// Cluster node currently recognized as leader.
    pub recognized_leader: Option<NodeId>,
    /// Monotonic revision number of this state snapshot.
    pub state_revision: u64,
}

impl LeaseSnapshot {
    /// Creates the initial standby follower state snapshot.
    #[must_use]
    pub fn initial_follower() -> Self {
        todo!()
    }

    /// Verifies whether the snapshot represents active, valid leadership.
    #[must_use]
    pub fn is_active_principal(&self, now: Timestamp) -> bool {
        todo!()
    }
}

/// Configuration settings for the reactive stream pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReactiveLeaseConfig {
    /// Node identifier.
    pub node_id: NodeId,
    /// JetStream lease TTL duration.
    pub lease_ttl: Duration,
    /// Grace period before considering heartbeats timed out.
    pub heartbeat_grace_period: Duration,
    /// Periodic tick interval for pipeline clock checks.
    pub tick_interval: Duration,
}

impl ReactiveLeaseConfig {
    /// Validates the configuration.
    ///
    /// # Errors
    /// Returns [`crate::error::ReactiveError::InvalidConfig`] if invalid.
    pub fn validate(&self) -> Result<(), crate::error::ReactiveError> {
        todo!()
    }
}
