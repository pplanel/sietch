//! The side that does things.

use std::future::Future;

use sietch_common::Clock;

use crate::machine::{Command, Event, LeaseMachine};

/// Why a driver stopped.
#[derive(Debug, thiserror::Error)]
pub enum DriverError {
    /// A world adapter (arbiter, process watch, socket) failed in a way the machine cannot
    /// absorb as an [`Event`].
    #[error("a world adapter failed")]
    World(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// Owns every effect and feeds the machine.
///
/// Two drivers are expected: one where `LeaseD` is the daemon's parent (events from `waitpid`),
/// one where it is a launchd sibling (events from kqueue plus the socket). The machine is the
/// same for both.
pub trait Driver: Send {
    /// Wait for the next thing that happens in the world and describe it as an [`Event`].
    ///
    /// # Errors
    /// [`DriverError::World`] when the world cannot be observed any more.
    fn next_event(&mut self) -> impl Future<Output = Result<Event, DriverError>> + Send;

    /// Perform `command`. Results come back through [`Driver::next_event`], never here.
    ///
    /// # Errors
    /// [`DriverError::World`] when the effect cannot even be started.
    fn execute(&mut self, command: Command)
    -> impl Future<Output = Result<(), DriverError>> + Send;
}

/// Run `machine` against `driver` until the driver fails.
///
/// This is the whole of `LeaseD`'s run loop: `next_event`, `handle`, `execute` each command in
/// order.
///
/// # Errors
/// [`DriverError`] from the driver.
pub async fn run<D, K>(
    machine: &mut LeaseMachine,
    driver: &mut D,
    clock: &K,
) -> Result<(), DriverError>
where
    D: Driver,
    K: Clock,
{
    todo!()
}
