//! # `LeaseD`, proposal C: a sans-I/O state machine
//!
//! **This crate is a proposal. Every body is `todo!()`; only types, signatures and traits are
//! real.** Read it with `cargo doc --no-deps`.
//!
//! ## The idea in one paragraph
//!
//! All of `LeaseD`'s *rules* (who holds the lease, the mandate, refusing an old one, when to
//! step down, who is next) live in one **pure state machine**, [`LeaseMachine`]. It does no
//! I/O, reads no clock and spawns nothing: it takes an [`Event`] and a
//! [`Timestamp`](sietch_common::Timestamp) and returns [`Command`]s. A thin [`Driver`] owns every
//! effect (NATS, kqueue or `waitpid`, the socket, timers) and feeds the machine. Whether `LeaseD`
//! is the parent or a launchd sibling of the daemon becomes a **driver choice**, not an
//! architecture choice: the machine only sees [`Event::DaemonExited`].
//!
//! ```text
//!   world ──► Driver ──Event──► LeaseMachine ──Command──► Driver ──► world
//!   (NATS, process, socket)        (pure, total)            (executes)
//! ```
//!
//! ## Why this shape
//!
//! ADR 0009's rules are subtle (renew only while heartbeats arrive; release early only when
//! the death is *known*; a lost renewal means step down; the next mandate on every take).
//! They are exactly the rules most worth testing exhaustively, and a pure machine can be
//! tested by feeding event sequences with a fixed [`Timestamp`](sietch_common::Timestamp) and
//! asserting on commands: no sleeps, no sockets, no NATS (CONVENTIONS §13), even for races such as
//! "renewal fails while the daemon exits".
//!
//! ## Trade-offs (read this to evaluate C)
//!
//! | Pro | Con |
//! |---|---|
//! | Rules are deterministic and exhaustively testable | An extra layer: every effect is a round trip through [`Event`]/[`Command`] |
//! | Parent vs sibling is swappable without touching rules | Does not itself decide the open parent/sibling question; it defers it to the driver |
//! | The machine can be model-checked or replayed from a log of events | Correlating async results needs [`CorrelationId`]s |
//!
//! ## Open questions this proposal surfaces
//!
//! - Command ordering guarantees: the driver must apply commands in the order returned.
//! - Fencing across keys is the arbiter's contract ([`Command::Renew`] carries the [`Fence`]); the
//!   machine only decides *when* to ask.

#![allow(
    clippy::todo,
    clippy::needless_pass_by_value,
    dead_code,
    unused_variables,
    reason = "architecture proposal: bodies are intentionally `todo!()`, see the crate docs"
)]

mod driver;
mod machine;
mod types;

pub use driver::{Driver, DriverError, run};
pub use machine::{Command, Event, LeaseMachine, MachineConfig, State};
pub use types::{CorrelationId, DeathKind, Fence, Mandate, Role, RoleView};
