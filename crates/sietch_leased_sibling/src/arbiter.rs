//! The arbiter. Same contract as in every proposal; it is the part ADR 0009 already fixes.

use std::{future::Future, time::Duration};

use sietch_common::{AgentId, Timestamp};

use crate::watch::ProcessIdentity;

/// The number of the period during which a daemon is principal (GLOSSARY: mandate).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mandate(u64);

impl Mandate {
    /// The mandate after this one.
    #[must_use]
    pub const fn next(self) -> Self {
        todo!()
    }
}

/// A time-limited right to be principal.
///
/// Unlike proposal A, B writes the holder's [`ProcessIdentity`] into the lease record. A
/// follower `LeaseD` on another machine can then tell "the holder's process is dead, and I know
/// it is the same process" from "the holder is merely silent".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lease {
    /// The mandate.
    pub mandate: Mandate,
    /// The machine that holds it.
    pub holder: AgentId,
    /// The process that said hello on the holder.
    pub process: ProcessIdentity,
    /// When it lapses if not renewed.
    pub expires_at: Timestamp,
    /// The stream sequence it was written at: the fencing token.
    pub sequence: u64,
}

/// The shared source of truth for the lease (NATS `JetStream` in production).
pub trait Arbiter: Send + Sync {
    /// Take the lease if nobody holds it or it lapsed; yields the next mandate.
    ///
    /// # Errors
    /// [`ArbiterError::Held`] when another unexpired lease exists;
    /// [`ArbiterError::Unreachable`] when the cluster cannot be reached.
    fn acquire(
        &self,
        process: ProcessIdentity,
        ttl: Duration,
    ) -> impl Future<Output = Result<Lease, ArbiterError>> + Send;

    /// Extend the lease.
    ///
    /// # Errors
    /// [`ArbiterError::Lost`] when it is no longer current: the daemon must be demoted.
    fn renew(
        &self,
        lease: &Lease,
        ttl: Duration,
    ) -> impl Future<Output = Result<Lease, ArbiterError>> + Send;

    /// Release early; only when a death signal is **confirmed** by [`ProcessIdentity`].
    ///
    /// # Errors
    /// [`ArbiterError::Unreachable`]; the lease then lapses by TTL, which is safe.
    fn release(&self, lease: &Lease) -> impl Future<Output = Result<(), ArbiterError>> + Send;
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
    /// The lease lapsed or was taken.
    #[error("the lease was lost")]
    Lost,
    /// The cluster could not be reached.
    #[error("the arbiter is unreachable")]
    Unreachable(#[source] Box<dyn std::error::Error + Send + Sync>),
}
