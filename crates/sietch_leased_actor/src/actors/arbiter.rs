//! Distributed consensus arbiter actor managing NATS JetStream lease states.

use std::time::Duration;
use tokio::sync::mpsc;
use sietch_common::Timestamp;
use crate::error::ActorError;
use crate::messages::{ArbiterCommand, ArbiterEvent};
use crate::types::{FencingToken, Mandate, NodeId};

/// Handle to the arbiter actor for dispatching consensus commands.
#[derive(Debug, Clone)]
pub struct ArbiterHandle {
    pub(crate) command_tx: mpsc::Sender<ArbiterCommand>,
}

impl ArbiterHandle {
    /// Requests lease acquisition for this node with compare-and-swap semantics.
    ///
    /// # Errors
    /// Returns [`ActorError`] if acquisition fails or is refused.
    pub async fn acquire(
        &self,
        node: NodeId,
        ttl: Duration,
    ) -> Result<(Mandate, u64, Timestamp), ActorError> {
        todo!()
    }

    /// Renews an active lease in NATS JetStream.
    ///
    /// # Errors
    /// Returns [`ActorError`] if renewal is rejected due to fencing violation or timeout.
    pub async fn renew(&self, token: FencingToken, ttl: Duration) -> Result<Timestamp, ActorError> {
        todo!()
    }

    /// Fast-releases the lease immediately upon daemon termination.
    ///
    /// # Errors
    /// Returns [`ActorError`] if release command fails.
    pub async fn release(&self, token: FencingToken) -> Result<(), ActorError> {
        todo!()
    }
}

/// Actor owning the NATS JetStream connection and consensus stream logic.
#[derive(Debug)]
pub struct ArbiterActor {
    pub(crate) command_rx: mpsc::Receiver<ArbiterCommand>,
    pub(crate) event_tx: mpsc::Sender<ArbiterEvent>,
}

impl ArbiterActor {
    /// Creates a new arbiter actor and its handle.
    #[must_use]
    pub fn new(capacity: usize, event_tx: mpsc::Sender<ArbiterEvent>) -> (Self, ArbiterHandle) {
        todo!()
    }

    /// Runs the consensus event loop.
    ///
    /// # Errors
    /// Returns [`ActorError`] on unrecoverable stream error.
    pub async fn run(self) -> Result<(), ActorError> {
        todo!()
    }
}
