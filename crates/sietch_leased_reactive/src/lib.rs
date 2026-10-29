//! # `sietch_leased_reactive`: Proposal 3 — Reactive Stream Pipeline & Event-Sourced Architecture
//!
//! **This crate is an architectural proposal for LeaseD. Every body is `todo!()`; only types,
//! signatures, and traits are real.** Read this documentation with `cargo doc --no-deps`.
//!
//! ## 1. Architectural Philosophy
//!
//! Traditional distributed daemons rely heavily on shared mutable state protected by locks (`Arc<RwLock<LeaseState>>`).
//! Under high contention or asynchronous event bursts (heartbeats arriving while a NATS renewal finishes and a kernel
//! process event fires), lock ordering deadlocks, priority inversions, and non-deterministic state mutations frequently occur.
//!
//! `sietch_leased_reactive` models LeaseD as a **pure reactive stream pipeline**:
//!
//! ```text
//!    ProcessStream   ──┐
//!    (kqueue/waitpid)  │
//!                      ├─► merge_event_streams() ──► reduce_state() ──► watch::Sender<LeaseSnapshot>
//!    HeartbeatStream ──┤        (multiplex)             (pure fold)               │
//!    (Unix IPC Socket) │                                                          ├─► ActionSink (NATS)
//!                      │                                                          ├─► ActionSink (IPC)
//!    ClusterStream   ──┘                                                          └─► ActionSink (Observability)
//!    (NATS JetStream)
//! ```
//!
//! - **Pure State Reduction**: The consensus state transition function [`reduce_state`]
//!   is completely pure and synchronous: `(State, Event) -> (NextState, Vec<Action>)`. It touches no clock, performs no I/O,
//!   and holds no locks.
//! - **Deterministic Event Sourcing**: Every state mutation is represented by an immutable [`LeaseSnapshot`].
//!   Outbound side-effects are captured as discrete [`OutboundAction`] descriptions dispatched to asynchronous sinks.
//! - **Auditability**: The pipeline naturally integrates with Sietch's `sietch_observability` ledger, emitting
//!   every state transition as an auditable log entry for post-mortem analysis and replay testing.
//!
//! ## 2. Failure Recovery & Invariants
//!
//! 1. **Fast SIGKILL Detection**:
//!    The `ProcessEventSource` streams process termination events. The moment a `SIGKILL` or crash is observed,
//!    `reduce_state` immediately transitions the snapshot to `Role::Follower` and yields [`OutboundAction::FastReleaseLease`],
//!    preempting any pending renewals and liberating the JetStream lease in milliseconds.
//!
//! 2. **Heartbeat Liveness & Hang Detection**:
//!    `InboundEvent::ClockTick` events are periodically injected. If `now - last_heartbeat > heartbeat_grace_period`,
//!    `reduce_state` refuses to emit renewal actions, allowing the NATS lease TTL to expire.
//!
//! 3. **Monotonic Fencing**:
//!    `reduce_state` verifies that every lease grant possesses a strictly increasing mandate, rejecting any
//!    regression attempts with [`ReducerError::NonMonotonicMandate`].
//!
//! ## 3. Trade-off Matrix (Evaluating Proposal 3)
//!
//! | Dimension | Strengths (Pros) | Trade-offs (Cons) |
//! |---|---|---|
//! | **Determinism** | Pure `reduce_state` function is 100% deterministically unit-testable by feeding vectors of events; zero mock timers or network mocks needed. | Asynchronous I/O must be adapted into `Stream` and `ActionSink` abstractions. |
//! | **Concurrency** | Completely lock-free; state is updated via atomic broadcast channels (`tokio::sync::watch`). | Multiplexed stream combinators require careful handling of stream fusion and backpressure. |
//! | **Auditability**| Outbound actions include structured audit records directly exportable to JSONL ledgers for test replay. | Slightly higher allocation overhead due to event and action enum representations. |
//! | **Simplicity**  | The entire business logic lives in a single pure module ([`reducer`]); I/O lives strictly at edges. | Developers accustomed to imperative state machines must think in stream folds. |
//!
//! ## 4. Conformance to Sietch Conventions
//!
//! - **`todo!()` Bodies**: Every method body strictly consists of `todo!()`.
//! - **Typed Errors**: Each layer defines its own error enum ([`StreamError`], [`ReducerError`], [`SinkError`]) wrapped in [`ReactiveError`].
//! - **Rustdoc Complete**: Full documentation on types, signatures, and traits for evaluation via `cargo doc --no-deps`.

#![allow(
    clippy::todo,
    clippy::needless_pass_by_value,
    clippy::doc_markdown,
    dead_code,
    unused_variables,
    reason = "architecture proposal: bodies are intentionally `todo!()`, see the crate docs"
)]

pub mod error;
pub mod events;
pub mod pipeline;
pub mod reducer;
pub mod sinks;
pub mod streams;
pub mod types;

// Re-exports
pub use error::{ReactiveError, ReducerError, SinkError, StreamError};
pub use events::{InboundEvent, OutboundAction};
pub use pipeline::ReactiveLeasePipeline;
pub use reducer::reduce_state;
pub use sinks::ActionSink;
pub use streams::{
    merge_event_streams, BoxedEventStream, ClusterEventSource, HeartbeatEventSource,
    ProcessEventSource,
};
pub use types::{
    DaemonHeartbeat, FencingToken, LeaseSnapshot, Mandate, NodeId,
    ProcessTermination, ReactiveLeaseConfig, Role,
};
