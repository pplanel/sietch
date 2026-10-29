//! Reactive stream pipeline driver driving the state fold and action dispatch.

use tokio::sync::watch;
use crate::error::ReactiveError;
use crate::sinks::ActionSink;
use crate::streams::BoxedEventStream;
use crate::types::{LeaseSnapshot, ReactiveLeaseConfig};

/// Reactive consensus pipeline coordinating event ingestion, pure state folding, and action execution.
pub struct ReactiveLeasePipeline {
    config: ReactiveLeaseConfig,
    state_tx: watch::Sender<LeaseSnapshot>,
    state_rx: watch::Receiver<LeaseSnapshot>,
    sink: Box<dyn ActionSink>,
}

impl std::fmt::Debug for ReactiveLeasePipeline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReactiveLeasePipeline")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl ReactiveLeasePipeline {
    /// Constructs a new reactive pipeline instance.
    #[must_use]
    pub fn new(config: ReactiveLeaseConfig, sink: Box<dyn ActionSink>) -> Self {
        todo!()
    }

    /// Returns a watch receiver allowing callers to subscribe to immutable state snapshot changes.
    #[must_use]
    pub fn subscribe(&self) -> watch::Receiver<LeaseSnapshot> {
        todo!()
    }

    /// Runs the reactive event loop, continuously folding inbound events into the state
    /// and dispatching outbound actions to the sink.
    ///
    /// # Errors
    /// Returns [`ReactiveError`] if stream polling fails or an unrecoverable reducer error occurs.
    pub async fn run(
        &mut self,
        merged_stream: BoxedEventStream,
    ) -> Result<(), ReactiveError> {
        todo!()
    }
}
