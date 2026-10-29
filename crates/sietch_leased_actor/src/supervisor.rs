//! Actor supervision tree and structured lifecycle orchestration.

use tokio::task::JoinSet;
use crate::error::ActorError;
use crate::types::ActorLeaseConfig;

/// Supervision strategy applied when an actor crashes or terminates unexpectedly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupervisionStrategy {
    /// If any single actor crashes, terminate the entire supervisor and step down.
    OneForAll,
    /// Restart isolated actors (e.g. IPC connection listener) while preserving consensus arbiter.
    RestForOne,
}

/// Root supervisor managing the tasks of the LeaseD actor subsystem.
#[derive(Debug)]
pub struct ActorSupervisor {
    config: ActorLeaseConfig,
    strategy: SupervisionStrategy,
}

impl ActorSupervisor {
    /// Creates a new supervisor instance.
    #[must_use]
    pub const fn new(config: ActorLeaseConfig, strategy: SupervisionStrategy) -> Self {
        Self { config, strategy }
    }

    /// Spawns the actor topology within a structured [`JoinSet`] and monitors task health.
    ///
    /// The topology includes:
    /// - [`crate::ProcessWatcherActor`]: Watches local daemon kernel signals (SIGKILL, exit).
    /// - [`crate::ArbiterActor`]: Owns JetStream consensus, lease renewals, and fencing tokens.
    /// - [`crate::IpcServerActor`]: Owns the Unix domain socket server and daemon communications.
    /// - [`crate::CoordinatorActor`]: Orchestrates events, heartbeat timeouts, and fast release.
    ///
    /// # Errors
    /// Returns [`ActorError`] if actor initialization fails or an unrecoverable failure occurs.
    pub async fn run_supervised(self, daemon_pid: u32) -> Result<(), ActorError> {
        todo!()
    }

    /// Spawns sub-actors into the provided join set.
    ///
    /// # Errors
    /// Returns [`ActorError`] on actor construction failure.
    pub fn spawn_actors(&self, join_set: &mut JoinSet<Result<(), ActorError>>, daemon_pid: u32) -> Result<(), ActorError> {
        todo!()
    }
}
