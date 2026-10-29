//! Local IPC server actor communicating with the daemon over Unix domain sockets.

use tokio::sync::mpsc;
use crate::error::ActorError;
use crate::messages::{IpcCommand, IpcEvent};
use crate::types::{Mandate, Role};

/// Handle to the IPC server actor.
#[derive(Debug, Clone)]
pub struct IpcHandle {
    pub(crate) command_tx: mpsc::Sender<IpcCommand>,
}

impl IpcHandle {
    /// Broadcasts the current role and mandate to the daemon.
    ///
    /// # Errors
    /// Returns [`ActorError`] if mailbox communication fails.
    pub async fn broadcast_role(&self, role: Role, mandate: Option<Mandate>) -> Result<(), ActorError> {
        todo!()
    }

    /// Transmits an emergency halt command ordering the daemon to stop writes.
    ///
    /// # Errors
    /// Returns [`ActorError`] if dispatch fails.
    pub async fn emergency_halt(&self, reason: String) -> Result<(), ActorError> {
        todo!()
    }
}

/// Actor owning the Unix domain socket listener and framing codecs.
#[derive(Debug)]
pub struct IpcServerActor {
    pub(crate) command_rx: mpsc::Receiver<IpcCommand>,
    pub(crate) event_tx: mpsc::Sender<IpcEvent>,
}

impl IpcServerActor {
    /// Constructs a new IPC actor and handle.
    #[must_use]
    pub fn new(capacity: usize, event_tx: mpsc::Sender<IpcEvent>) -> (Self, IpcHandle) {
        todo!()
    }

    /// Runs the IPC connection listener loop.
    ///
    /// # Errors
    /// Returns [`ActorError`] on socket bind or protocol failure.
    pub async fn run(self) -> Result<(), ActorError> {
        todo!()
    }
}
