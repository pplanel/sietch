//! # `sietch_leased_actor`: Proposal 2 — Actor-Based Concurrency & Fault-Isolation Architecture
//!
//! **This crate is an architectural proposal for LeaseD. Every body is `todo!()`; only types,
//! signatures, and traits are real.** Read this documentation with `cargo doc --no-deps`.
//!
//! ## 1. Architectural Philosophy
//!
//! `LeaseD` is tasked with managing three fundamentally asynchronous concerns that operate at
//! completely different cadences, latencies, and failure modes:
//!
//! 1. **OS Kernel Event Loop**: Intercepting process death (`SIGKILL`, exit, crash) via macOS `kqueue(EVFILT_PROC)`
//!    in sub-millisecond real time.
//! 2. **Local IPC Socket Loop**: Serving Unix domain socket traffic, receiving heartbeats from the daemon,
//!    and broadcasting role updates.
//! 3. **Distributed Raft Consensus**: Managing NATS JetStream lease streams across a 3-node voting cluster (VPS + 2 Macs),
//!    subject to network jitter, timeouts, and reconnect backoffs.
//!
//! If these concerns share a monolithic execution loop or mutable state locks (`Arc<Mutex<State>>`),
//! network latency in NATS can stall process death detection, or a slow IPC consumer can block lease renewals.
//!
//! `sietch_leased_actor` decomposes LeaseD into **isolated, supervised actors** communicating strictly
//! via bounded Tokio message mailboxes:
//!
//! ```text
//!    ┌───────────────────────────┐
//!    │   ProcessWatcherActor     │ ──WatcherSignal::ProcessTerminated──► ┌──────────────────────────┐
//!    │   (kqueue / EVFILT_PROC)  │                                       │                          │
//!    └───────────────────────────┘                                       │                          │
//!                                                                        │                          │
//!    ┌───────────────────────────┐                                       │     CoordinatorActor     │
//!    │      IpcServerActor       │ ──IpcEvent::HeartbeatReceived───────► │ (state & policy routing) │
//!    │     (Unix Domain Sock)    │ ◄──IpcCommand::BroadcastRole───────── │                          │
//!    └───────────────────────────┘                                       │                          │
//!                                                                        │                          │
//!    ┌───────────────────────────┐                                       │                          │
//!    │       ArbiterActor        │ ◄──ArbiterCommand::Renew / Release─── │                          │
//!    │     (NATS JetStream)      │ ──ArbiterEvent::LeaseAcquired───────► └──────────────────────────┘
//!    └───────────────────────────┘
//! ```
//!
//! ## 2. Failure Domain Isolation & Supervision
//!
//! In accordance with Erlang/OTP principles adapted to Tokio structured concurrency ([`tokio::task::JoinSet`]):
//!
//! - **Fault Containment**: A transient failure in local IPC framing does not disrupt the consensus renewal loop.
//! - **Fast SIGKILL Release**: When [`ProcessWatcherActor`] catches process termination,
//!   it dispatches an immediate signal directly to the coordinator, which commands [`ArbiterActor`]
//!   to execute an immediate fast lease release in JetStream, bypassing the TTL.
//! - **Hung Daemon Detection**: If [`IpcServerActor`] stops receiving heartbeats within
//!   [`ActorLeaseConfig::heartbeat_grace_period`], the coordinator ceases renewing the lease, causing TTL expiry
//!   and allowing cluster failover.
//!
//! ## 3. Trade-off Matrix (Evaluating Proposal 2)
//!
//! | Dimension | Strengths (Pros) | Trade-offs (Cons) |
//! |---|---|---|
//! | **Concurrency** | Absolute isolation between network I/O, IPC framing, and OS kernel process events. Zero lock contention. | Message passing introduces channel overhead and serialization indirection. |
//! | **Fault Isolation**| Subsystem panics or disconnects can be restarted independently without bringing down the consensus arbiter. | Actor supervision trees are more complex to orchestrate than a single loop. |
//! | **Responsiveness** | Process death events preempt all normal message traffic, ensuring the fastest possible failover upon SIGKILL. | Mailbox backpressure must be explicitly budgeted (`mailbox_capacity`). |
//! | **Extensibility** | New transports or metrics reporters can be attached as additional actors without touching existing logic. | Asynchronous request-reply flows require oneshot response channels. |
//!
//! ## 4. Conformance to Sietch Conventions
//!
//! - **`todo!()` Bodies**: Every method body strictly consists of `todo!()`.
//! - **Typed Errors**: Each subsystem has its own `thiserror` error enum ([`ArbiterError`], [`WatcherError`], [`IpcError`]) wrapped in [`ActorError`].
//! - **Downwards Dependencies**: Core domain types are pure; async runtime concerns are encapsulated in actors.

#![allow(
    clippy::todo,
    clippy::needless_pass_by_value,
    clippy::doc_markdown,
    dead_code,
    unused_variables,
    reason = "architecture proposal: bodies are intentionally `todo!()`, see the crate docs"
)]

pub mod actors;
pub mod error;
pub mod messages;
pub mod supervisor;
pub mod types;

// Re-exports
pub use actors::{
    ArbiterActor, ArbiterHandle, CoordinatorActor, CoordinatorHandle, IpcHandle,
    IpcServerActor, ProcessWatcherActor, WatcherHandle,
};
pub use error::{ActorError, ArbiterError, IpcError, MailboxError, WatcherError};
pub use messages::{
    ArbiterCommand, ArbiterEvent, CoordinatorMessage, IpcCommand, IpcEvent,
    WatcherCommand, WatcherSignal,
};
pub use supervisor::{ActorSupervisor, SupervisionStrategy};
pub use types::{
    ActorLeaseConfig, FencingToken, HeartbeatPayload, Mandate, NodeId,
    ProcessTermination, Role,
};
