//! `LeaseD` itself: the run loop that ties the arbiter, the child and the IPC together.

use std::time::Duration;

use sietch_common::Clock;

use crate::{
    arbiter::{Arbiter, ArbiterError, Priority},
    child::{ChildError, ChildExit, ChildProcess, DaemonCommand},
    ipc::{HeartbeatGate, IpcError, IpcServer},
};

/// Settings read once by the binary (CONVENTIONS §8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaseDConfig {
    /// How long a lease lives without renewal.
    pub ttl: Duration,
    /// How often `LeaseD` renews; must be well under `ttl`.
    pub renew_every: Duration,
    /// How long without a heartbeat before the daemon counts as hung.
    pub heartbeat_timeout: Duration,
    /// Who takes over first.
    pub priority: Priority,
    /// How to start the daemon.
    pub command: DaemonCommand,
}

/// How a [`LeaseD::run`] ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The daemon exited and `LeaseD` released the lease early.
    DaemonExited(ChildExit),
    /// The lease could not be renewed: the daemon was killed and the role is follower.
    SteppedDown,
}

/// The lease supervisor. One per machine, parent of the daemon.
///
/// Generic over its seams so tests use the in-memory arbiter, a fake child and a fake clock
/// (CONVENTIONS §13).
#[derive(Debug)]
pub struct LeaseD<A, C, I, K> {
    arbiter: A,
    child: C,
    ipc: I,
    clock: K,
    config: LeaseDConfig,
}

impl<A, C, I, K> LeaseD<A, C, I, K>
where
    A: Arbiter,
    C: ChildProcess,
    I: IpcServer + HeartbeatGate,
    K: Clock,
{
    /// Assemble `LeaseD` from its seams.
    #[must_use]
    pub fn new(arbiter: A, ipc: I, clock: K, config: LeaseDConfig) -> Self {
        todo!()
    }

    /// Run until the daemon exits or the lease is lost.
    ///
    /// Loop: spawn the daemon as a follower; try to acquire when the priority list allows;
    /// renew while heartbeats arrive; on child exit release early; on `Lost`, kill the child.
    ///
    /// # Errors
    /// [`LeaseDError`] when the arbiter is unreachable past the TTL, the child cannot be
    /// spawned, or the IPC fails.
    pub async fn run(&mut self) -> Result<Outcome, LeaseDError> {
        todo!()
    }
}

/// Why `LeaseD` stopped abnormally.
#[derive(Debug, thiserror::Error)]
pub enum LeaseDError {
    /// The arbiter failed.
    #[error("arbiter failed")]
    Arbiter(#[from] ArbiterError),
    /// The child process failed.
    #[error("child process failed")]
    Child(#[from] ChildError),
    /// The IPC failed.
    #[error("ipc failed")]
    Ipc(#[from] IpcError),
}
