//! `LeaseD` itself.

use std::time::Duration;

use sietch_common::Clock;

use crate::{
    arbiter::{Arbiter, ArbiterError},
    protocol::{SocketError, SocketGuard},
    watch::{ProcessWatch, WatchError},
};

/// Settings read once by the binary (CONVENTIONS §8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaseDConfig {
    /// How long a lease lives without renewal.
    pub ttl: Duration,
    /// How often to renew; well under `ttl`.
    pub renew_every: Duration,
    /// Silence after which the daemon counts as hung.
    pub heartbeat_timeout: Duration,
}

/// The lease supervisor. One per machine, a sibling of the daemon under launchd.
///
/// Lifecycle of one daemon incarnation: wait for `Hello` → arm the watch → try to acquire →
/// publish the role → renew while heartbeats arrive → on a death signal, release early if
/// confirmed → go back to waiting for the next `Hello` (launchd restarted the daemon).
#[derive(Debug)]
pub struct LeaseD<A, W, G, K> {
    arbiter: A,
    watch: W,
    guard: G,
    clock: K,
    config: LeaseDConfig,
}

impl<A, W, G, K> LeaseD<A, W, G, K>
where
    A: Arbiter,
    W: ProcessWatch,
    G: SocketGuard,
    K: Clock,
{
    /// Assemble `LeaseD` from its seams.
    #[must_use]
    pub fn new(arbiter: A, watch: W, guard: G, clock: K, config: LeaseDConfig) -> Self {
        todo!()
    }

    /// Serve forever: one daemon incarnation after another.
    ///
    /// # Errors
    /// [`LeaseDError`] only for faults `LeaseD` cannot absorb; a daemon dying is normal and
    /// is handled inside the loop.
    pub async fn run(&mut self) -> Result<(), LeaseDError> {
        todo!()
    }
}

/// Why `LeaseD` stopped.
#[derive(Debug, thiserror::Error)]
pub enum LeaseDError {
    /// The arbiter failed.
    #[error("arbiter failed")]
    Arbiter(#[from] ArbiterError),
    /// The process watch failed.
    #[error("process watch failed")]
    Watch(#[from] WatchError),
    /// The socket failed.
    #[error("socket failed")]
    Socket(#[from] SocketError),
}
