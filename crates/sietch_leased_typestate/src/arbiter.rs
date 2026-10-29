//! Consensus arbiter trait and NATS JetStream lease protocol types.

use std::time::Duration;
use sietch_common::Timestamp;
use crate::error::ArbiterError;
use crate::types::{FencingToken, Mandate, NodeId};

/// Representation of an active lease in the distributed cluster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClusterLeaseRecord {
    /// Node holding the lease.
    pub holder: NodeId,
    /// Mandate assigned to this lease term.
    pub mandate: Mandate,
    /// Raft stream sequence number in NATS JetStream.
    pub stream_sequence: u64,
    /// Absolute timestamp when the lease expires if not renewed.
    pub expires_at: Timestamp,
}

/// Result of a successful lease acquisition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaseAcquisition {
    /// Granted mandate.
    pub mandate: Mandate,
    /// JetStream sequence number ensuring monotonic ordering.
    pub stream_sequence: u64,
    /// Lease expiration deadline.
    pub expires_at: Timestamp,
}

/// Abstract contract for interacting with the NATS JetStream consensus cluster.
///
/// In production, this talks to the 3-node voting cluster (VPS + 2 Macs).
/// In unit tests, an in-memory mock simulates race conditions, partitions, and atomic refusal.
pub trait ClusterArbiter: std::fmt::Debug + Send + Sync {
    /// Reads the current cluster lease record if one exists.
    ///
    /// # Errors
    /// Returns [`ArbiterError`] if cluster connection or stream lookup fails.
    fn read_current_lease(&self) -> Result<Option<ClusterLeaseRecord>, ArbiterError>;

    /// Attempts to acquire the cluster lease using compare-and-swap semantics.
    ///
    /// Must atomically succeed only if the previous lease is expired or absent,
    /// and increment the mandate counter.
    ///
    /// # Errors
    /// Returns [`ArbiterError::LeaseHeldByOther`] if another node holds an unexpired lease.
    fn acquire_lease(
        &self,
        node: &NodeId,
        ttl: Duration,
        expected_seq: Option<u64>,
    ) -> Result<LeaseAcquisition, ArbiterError>;

    /// Renews an already held lease, pushing forward the expiration deadline.
    ///
    /// Atomic fencing check: Fails immediately if the lease stream sequence has advanced
    /// or if another node superseded the mandate.
    ///
    /// # Errors
    /// Returns [`ArbiterError::FencingViolation`] if an old mandate is rejected.
    fn renew_lease(
        &self,
        node: &NodeId,
        token: &FencingToken,
        ttl: Duration,
    ) -> Result<Timestamp, ArbiterError>;

    /// Releases the lease immediately upon detection of daemon death or shutdown.
    ///
    /// Fast release bypasses waiting for the TTL to expire, minimizing failover latency.
    ///
    /// # Errors
    /// Returns [`ArbiterError`] if release command fails in JetStream.
    fn release_lease(&self, node: &NodeId, token: &FencingToken) -> Result<(), ArbiterError>;
}
