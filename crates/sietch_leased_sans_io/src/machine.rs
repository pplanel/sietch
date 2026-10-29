//! The pure heart of `LeaseD`.

use std::time::Duration;

use sietch_common::Timestamp;

use crate::types::{CorrelationId, DeathKind, Fence, Mandate, RoleView};

/// Settings read once by the binary (CONVENTIONS §8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineConfig {
    /// How long a lease lives without renewal.
    pub ttl: Duration,
    /// How often to renew; well under `ttl`.
    pub renew_every: Duration,
    /// Silence after which the daemon counts as hung.
    pub heartbeat_timeout: Duration,
}

/// Where the machine is. Closed set; each variant says what may happen next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// No daemon is known to be running.
    NoDaemon,
    /// A daemon is up as follower; no lease request is in flight.
    Follower,
    /// A take of the lease is in flight.
    Acquiring(CorrelationId),
    /// The lease is held under this mandate.
    Principal(Mandate),
    /// Stepping down: the daemon is being told, and the lease released if allowed.
    SteppingDown,
}

/// Something that happened in the world. Everything the machine learns arrives as one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// A daemon came up and said hello.
    DaemonUp,
    /// The daemon sent a heartbeat.
    Heartbeat,
    /// The daemon is gone; see [`DeathKind`].
    DaemonExited(DeathKind),
    /// Time passed. The driver sends this on its timers; the machine never sleeps.
    Tick,
    /// A take of the lease succeeded, with the sequence it was written at.
    Acquired {
        /// Which command this answers.
        id: CorrelationId,
        /// The mandate granted.
        mandate: Mandate,
        /// The stream sequence, for fencing.
        sequence: u64,
    },
    /// A take was refused: someone else holds the lease.
    AcquireRefused(CorrelationId),
    /// A renewal succeeded.
    Renewed(CorrelationId),
    /// A renewal failed because the lease was lost: step down.
    RenewLost(CorrelationId),
    /// The arbiter could not be reached for this command.
    ArbiterUnreachable(CorrelationId),
}

/// An effect the machine asks the driver to perform, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Try to take the lease.
    Acquire(CorrelationId),
    /// Extend the lease, fenced.
    Renew(CorrelationId, Fence),
    /// Release early (only after a confirmed death).
    Release(Fence),
    /// Tell the daemon its role now.
    Publish(RoleView),
    /// Kill the daemon: a principal that lost the lease must stop writing.
    KillDaemon,
    /// Wake me with [`Event::Tick`] after this long.
    ArmTimer(Duration),
}

/// The rules of `LeaseD`, with no I/O.
///
/// Total: every `(State, Event)` pair has a defined result, including impossible-looking ones
/// such as `Renewed` while `NoDaemon`, which are ignored and logged by the driver.
#[derive(Debug)]
pub struct LeaseMachine {
    state: State,
    config: MachineConfig,
    last_heartbeat: Option<Timestamp>,
}

impl LeaseMachine {
    /// A machine with no daemon.
    #[must_use]
    pub fn new(config: MachineConfig) -> Self {
        todo!()
    }

    /// Where the machine is.
    #[must_use]
    pub const fn state(&self) -> State {
        todo!()
    }

    /// Apply `event` at `now`, returning the commands to execute in order.
    ///
    /// Deterministic: same state, event and `now` give the same commands.
    pub fn handle(&mut self, event: Event, now: Timestamp) -> Vec<Command> {
        todo!()
    }
}
