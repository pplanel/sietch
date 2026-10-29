//! Outbound action sink abstractions for executing side-effects asynchronously.

use crate::error::SinkError;
use crate::events::OutboundAction;

/// Abstract sink responsible for executing side-effects produced by the reducer.
pub trait ActionSink: Send + Sync {
    /// Dispatches an outbound action asynchronously.
    ///
    /// # Errors
    /// Returns [`SinkError`] if network transmission or socket write fails.
    fn dispatch_action(&mut self, action: OutboundAction) -> Result<(), SinkError>;

    /// Flushes any pending buffered actions.
    ///
    /// # Errors
    /// Returns [`SinkError`] on flush failure.
    fn flush(&mut self) -> Result<(), SinkError>;
}
