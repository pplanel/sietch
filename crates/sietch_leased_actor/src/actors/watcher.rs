//! OS-level process watcher actor.
//!
//! Exclusively manages kernel process event monitoring (e.g. macOS `kqueue(EVFILT_PROC)`
//! or Linux `pidfd`), decoupling kernel event loops from NATS I/O and IPC handling.

use tokio::sync::mpsc;
use crate::error::ActorError;
use crate::messages::{WatcherCommand, WatcherSignal};

/// Channel handle for interacting with the process watcher actor.
#[derive(Debug, Clone)]
pub struct WatcherHandle {
    pub(crate) command_tx: mpsc::Sender<WatcherCommand>,
}

impl WatcherHandle {
    /// Dispatches an attach command to watch the specified daemon PID.
    ///
    /// # Errors
    /// Returns [`ActorError`] if actor mailbox is closed or process is missing.
    pub async fn attach(&self, pid: u32) -> Result<(), ActorError> {
        todo!()
    }

    /// Asks the actor to perform a non-blocking check on process liveness.
    ///
    /// # Errors
    /// Returns [`ActorError`] if mailbox communication fails.
    pub async fn is_alive(&self) -> Result<bool, ActorError> {
        todo!()
    }
}

/// Actor running the OS process monitoring loop.
#[derive(Debug)]
pub struct ProcessWatcherActor {
    pub(crate) command_rx: mpsc::Receiver<WatcherCommand>,
    pub(crate) signal_tx: mpsc::Sender<WatcherSignal>,
}

impl ProcessWatcherActor {
    /// Creates a new process watcher actor and its external handle.
    #[must_use]
    pub fn new(capacity: usize, signal_tx: mpsc::Sender<WatcherSignal>) -> (Self, WatcherHandle) {
        todo!()
    }

    /// Runs the watcher event loop until channel termination.
    ///
    /// # Errors
    /// Returns [`ActorError`] on kernel filter fatal error.
    pub async fn run(self) -> Result<(), ActorError> {
        todo!()
    }
}
