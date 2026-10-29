//! # `sietch_leased_typestate`: Proposal 1 — Typestate-Driven Consensus & Supervision Protocol
//!
//! **This crate is an architectural proposal for LeaseD. Every body is `todo!()`; only types,
//! signatures, and traits are real.** Read this documentation with `cargo doc --no-deps`.
//!
//! ## 1. Architectural Philosophy
//!
//! In distributed single-principal systems (ADR 0008, ADR 0009), the most catastrophic failure mode
//! is a **split-brain or zombie writer**: a former principal continues to execute mutations after
//! its lease has expired or leadership has been transferred to another replica.
//!
//! `sietch_leased_typestate` solves this fundamental hazard by encoding operational roles and
//! consensus capability invariants directly into the **Rust type system**:
//!
//! - **Linear / Affine State Transitions**: Operational states (`Follower`, `Candidate`, `Principal`, `SteppedDown`)
//!   are represented as distinct types parameterizing [`LeaseD<S>`].
//! - **Zero Stale Handles**: State transitions consume `self` by value (`mut self` or `self -> Result<LeaseD<NewState>, ...>`).
//!   Once leadership is lost or stepped down, it is syntactically and statically impossible to invoke
//!   renewal or mint fencing tokens from the old handle.
//! - **Capability-Guarded Fencing**: The [`MandateGuard`] and [`FencingToken`] can only be created
//!   when the machine is proven to be in the [`Principal`] state.
//!
//! ```text
//!                           [ Lease Expired ]
//!                   ┌───────────────────────────────┐
//!                   │                               │
//!                   ▼                               │
//!             ┌───────────┐  claim_leadership()  ┌───────────┐
//!             │ Candidate │ ───────────────────► │ Principal │
//!             └─────┬─────┘     (promoted)       └─────┬─────┘
//!                   │                                  │
//!   (claim rejected)│                                  │ (heartbeat lost /
//!                   │                                  │  crash / SIGKILL)
//!                   ▼                                  ▼
//!             ┌───────────┐ recover_to_follower() ┌─────────────┐
//!             │ Follower  │ ◄──────────────────── │ SteppedDown │
//!             └───────────┘    (fast release)     └─────────────┘
//! ```
//!
//! ## 2. Core Invariants & Fencing Mechanism
//!
//! 1. **Monotonic Mandates (ADR 0008)**:
//!    Every time a node successfully claims leadership in NATS JetStream, a strictly monotonic
//!    [`Mandate`] counter is incremented. The JetStream stream acts as the authoritative Raft-backed
//!    consensus arbiter across the 3 voting nodes (VPS + 2 Macs).
//!
//! 2. **Atomic Fencing**:
//!    Writes to the shared runtime state store are tagged with a [`FencingToken`]. The storage engine
//!    enforces an atomic compare-and-swap (via JetStream's `expected_last_subject_sequence`). Any write
//!    originating from an outdated mandate is refused.
//!
//! 3. **Heartbeat-Gated Renewals**:
//!    `LeaseD<Principal>` renews its cluster lease in NATS JetStream *only* as long as valid, timely
//!    [`DaemonHeartbeat`]s are delivered over local Unix domain socket IPC. If the local daemon hangs
//!    or stalls, heartbeats cease, renewal is aborted, and the principal transitions into [`SteppedDown`].
//!
//! 4. **Fast SIGKILL Detection & Immediate Release**:
//!    `LeaseD` does not wait for lease TTL expiration when a daemon terminates abnormally.
//!    The [`DaemonProcessWatcher`] uses kernel event filters (`kqueue(EVFILT_PROC)` on macOS)
//!    to intercept `SIGKILL`, crash, or exit in sub-millisecond time, immediately triggering
//!    fast lease revocation in NATS JetStream so standby followers can assume leadership instantly.
//!
//! ## 3. Trade-off Matrix (Evaluating Proposal 1)
//!
//! | Dimension | Strengths (Pros) | Trade-offs (Cons) |
//! |---|---|---|
//! | **Type Safety** | Compile-time guarantee against split-brain mutations; cannot call `renew()` or `fencing_token()` on follower. | Requires type parameter threading (`LeaseD<S>`) and careful state-passing. |
//! | **Concurrency** | State transitions are explicit and linear; zero hidden lock contention inside state machines. | Outer runtime loop must match on transition enums (`ClaimOutcome`, `ElectionOutcome`). |
//! | **Fault Isolation**| Process watcher and consensus arbiter are decoupled via clean traits ([`ClusterArbiter`], [`DaemonProcessWatcher`]). | Integration requires driving the typestate progression via an outer asynchronous event loop. |
//! | **Testability** | Deterministic unit testing without networks or sleep timers; state transitions are verified statically and algebraically. | Mocking requires trait implementations for both arbiter and supervisor. |
//!
//! ## 4. Failure Modes & Recovery Scenarios
//!
//! - **Scenario A: Local Daemon SIGKILL**
//!   `DaemonProcessWatcher` triggers `wait_for_exit()` -> `LeaseD<Principal>` calls `step_down(StepDownReason::DaemonProcessDied)` ->
//!   produces `LeaseD<SteppedDown>` -> executes `recover_to_follower()` which calls `arbiter.release_lease()` ->
//!   NATS lease is freed within milliseconds -> remote follower is promoted.
//!
//! - **Scenario B: Local Daemon Hangs / Deadlocks**
//!   Local daemon stops sending IPC heartbeats -> `LeaseConfig::heartbeat_grace_period` expires ->
//!   `renew()` returns `Err(StepDownReason::HeartbeatTimeout)` -> principal transitions to `SteppedDown` ->
//!   aborts NATS renewals -> NATS TTL expires -> remote follower takes over.
//!
//! - **Scenario C: Network Partition (Cluster Isolation)**
//!   Local node loses quorum with the other 2 voting nodes in NATS JetStream ->
//!   `renew()` fails with `ArbiterError::ClusterUnavailable` -> principal immediately steps down and ceases all writes.

#![allow(
    clippy::todo,
    clippy::needless_pass_by_value,
    clippy::doc_markdown,
    dead_code,
    unused_variables,
    reason = "architecture proposal: bodies are intentionally `todo!()`, see the crate docs"
)]

pub mod arbiter;
pub mod error;
pub mod ipc;
pub mod protocol;
pub mod states;
pub mod supervisor;
pub mod types;

// Re-exports for public interface
pub use arbiter::{ClusterArbiter, ClusterLeaseRecord, LeaseAcquisition};
pub use error::{ArbiterError, IpcError, LeaseError, ProtocolError, SupervisorError};
pub use ipc::{
    DaemonIpcServer, InboundDaemonMessage, OutboundDaemonNotification,
};
pub use protocol::{ClaimOutcome, ElectionOutcome, LeaseD};
pub use states::{
    Candidate, Follower, LeaseState, MandateGuard, Principal, StepDownReason, SteppedDown,
};
pub use supervisor::{DaemonProcessWatcher, ExitReason, ProcessId};
pub use types::{
    DaemonHeartbeat, FencingToken, LeaseConfig, Mandate, NodeId, Role,
};
