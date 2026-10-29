//! Asynchronous event stream abstractions feeding into the reactive pipeline.

use std::pin::Pin;
use futures::Stream;
use crate::error::StreamError;
use crate::events::InboundEvent;

/// Pinned boxed stream of inbound consensus and lifecycle events.
pub type BoxedEventStream = Pin<Box<dyn Stream<Item = Result<InboundEvent, StreamError>> + Send>>;

/// Stream provider sourcing events from OS process monitoring (kqueue/EVFILT_PROC).
pub trait ProcessEventSource: Send + Sync {
    /// Creates a stream yielding process termination signals.
    fn into_event_stream(self: Box<Self>, pid: u32) -> BoxedEventStream;
}

/// Stream provider sourcing periodic heartbeats from the local daemon over IPC.
pub trait HeartbeatEventSource: Send + Sync {
    /// Creates a stream yielding inbound daemon heartbeats.
    fn into_event_stream(self: Box<Self>) -> BoxedEventStream;
}

/// Stream provider sourcing cluster consensus notifications from NATS JetStream.
pub trait ClusterEventSource: Send + Sync {
    /// Creates a stream yielding NATS lease grant, renewal, and loss events.
    fn into_event_stream(self: Box<Self>) -> BoxedEventStream;
}

/// Combines multiple asynchronous event streams into a single multiplexed stream.
pub fn merge_event_streams(
    process_stream: BoxedEventStream,
    heartbeat_stream: BoxedEventStream,
    cluster_stream: BoxedEventStream,
    tick_stream: BoxedEventStream,
) -> BoxedEventStream {
    todo!()
}
