//! The arbiter: the NATS `JetStream` cluster that decides who holds the lease.

use std::{future::Future, time::Duration};

use sietch_common::{AgentId, Timestamp};

/// The number of the period during which a daemon is principal (GLOSSARY: mandate).
///
/// Strictly increasing: taking the lease again always yields a larger one. A write carrying a
/// smaller mandate than the current one is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mandate(u64);

impl Mandate {
    /// The mandate after this one.
    #[must_use]
    pub const fn next(self) -> Self {
        todo!()
    }

    /// The number, for the wire and for logs.
    #[must_use]
    pub const fn get(self) -> u64 {
        todo!()
    }
}

/// A time-limited right to be principal, as the arbiter granted it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lease {
    /// The mandate this lease carries.
    pub mandate: Mandate,
    /// The daemon (by machine name) that holds it.
    pub holder: AgentId,
    /// When the arbiter will consider it lapsed if not renewed.
    pub expires_at: Timestamp,
    /// The stream sequence at which this lease was written: the fencing token.
    pub sequence: u64,
}

/// The token a state-store write presents so the arbiter can refuse it atomically when the
/// lease it was made under is no longer current.
///
/// This is the "expected-last-sequence" candidate of ADR 0009: one stream, one precondition,
/// valid across every key written under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fence {
    /// The mandate the writer believes it holds.
    pub mandate: Mandate,
    /// The stream sequence the write expects to be last.
    pub expected_last_sequence: u64,
}

/// The priority list Pedro configures: the first healthy daemon takes over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Priority(Vec<AgentId>);

impl Priority {
    /// Build the list.
    ///
    /// # Errors
    /// [`ArbiterError::EmptyPriority`] when `order` is empty.
    pub fn new(order: Vec<AgentId>) -> Result<Self, ArbiterError> {
        todo!()
    }

    /// Whether `candidate` is allowed to take the lease now, given who is healthy.
    #[must_use]
    pub fn may_take(&self, candidate: &AgentId, healthy: &[AgentId]) -> bool {
        todo!()
    }
}

/// The shared source of truth for the lease. The real adapter talks to NATS `JetStream`; the
/// in-memory adapter (a later ticket) is for tests.
pub trait Arbiter: Send + Sync {
    /// Try to take the lease. Succeeds only if nobody holds it or it lapsed; the new lease
    /// carries the next mandate.
    ///
    /// # Errors
    /// [`ArbiterError::Held`] when another daemon holds an unexpired lease;
    /// [`ArbiterError::Unreachable`] when the cluster cannot be reached.
    fn acquire(&self, ttl: Duration) -> impl Future<Output = Result<Lease, ArbiterError>> + Send;

    /// Extend `lease` by `ttl`. Fails if the lease was lost in the meantime.
    ///
    /// # Errors
    /// [`ArbiterError::Lost`] when `lease` is no longer current: the caller must step down.
    fn renew(
        &self,
        lease: &Lease,
        ttl: Duration,
    ) -> impl Future<Output = Result<Lease, ArbiterError>> + Send;

    /// Give the lease up early. Used only when the process watch *knows* the daemon is dead.
    ///
    /// # Errors
    /// [`ArbiterError::Unreachable`] when the cluster cannot be reached; the lease then lapses
    /// by TTL instead, which is safe, only slower.
    fn release(&self, lease: &Lease) -> impl Future<Output = Result<(), ArbiterError>> + Send;

    /// Check that `fence` is still the current one, atomically.
    ///
    /// # Errors
    /// [`ArbiterError::Lost`] when the fence is stale.
    fn fence(&self, fence: Fence) -> impl Future<Output = Result<(), ArbiterError>> + Send;
}

/// Why an arbiter operation failed.
#[derive(Debug, thiserror::Error)]
pub enum ArbiterError {
    /// Another daemon holds an unexpired lease.
    #[error("the lease is held by {holder}")]
    Held {
        /// The holder.
        holder: AgentId,
    },
    /// This daemon's lease lapsed or was taken: it must step down.
    #[error("the lease was lost")]
    Lost,
    /// The arbiter cluster could not be reached.
    #[error("the arbiter is unreachable")]
    Unreachable(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// A priority list needs at least one daemon.
    #[error("the priority list is empty")]
    EmptyPriority,
}
