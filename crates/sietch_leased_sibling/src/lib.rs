//! # `LeaseD`, proposal B: the launchd sibling
//!
//! **This crate is a proposal. Every body is `todo!()`; only types, signatures and traits are
//! real.** Read it with `cargo doc --no-deps`.
//!
//! ## The idea in one paragraph
//!
//! `LeaseD` and the daemon are **siblings**: two independent jobs of launchd, each restarted by
//! launchd and neither the parent of the other. This follows ADR 0009 to the letter:
//! "restarting a dead daemon is launchd's job, not the lease service's". `LeaseD` never spawns
//! anything. The daemon **announces itself** over a well-known Unix socket
//! ([`Hello`]); `LeaseD` then watches that process by kqueue (`EVFILT_PROC`/`NOTE_EXIT`) and by the
//! socket staying open, and renews the lease only while heartbeats arrive.
//!
//! ```text
//!   launchd ──► `LeaseD` (job 1)            launchd ──► daemon (job 2)
//!                 │  ▲                                  │
//!                 │  └── Hello / Heartbeat / WatchRole ◄┘   well-known unix socket
//!                 ▼
//!            Arbiter (NATS `JetStream` stream, expected-last-sequence)
//! ```
//!
//! ## The hard part: PID reuse
//!
//! A sibling cannot `waitpid`, so "pid 4711 is gone" can be a lie if the pid was recycled
//! before the watch was armed. B defends with a [`ProcessIdentity`]: the pid **and** the
//! process start time, re-read after arming the watch. If they differ, the watched process is
//! not the one that said hello and is treated as already exited.
//!
//! Three independent death signals, any one is enough ([`DeathSignal`]): the kqueue exit event,
//! the IPC socket closing, and heartbeat silence. The last also covers a hung daemon.
//!
//! ## Trade-offs (read this to evaluate B)
//!
//! | Pro | Con |
//! |---|---|
//! | Matches ADR 0009 literally; `LeaseD` survives any daemon change | A PID reuse window exists and must be closed by [`ProcessIdentity`] |
//! | Daemon upgrades and restarts need no `LeaseD` involvement | Needs socket discovery and a handshake; a rogue local process could say hello |
//! | Failure domains are independent: a `LeaseD` crash never kills the daemon | Daemon alive with `LeaseD` down is an unfenced state; the daemon must self-demote on socket loss |
//!
//! ## Open questions this proposal surfaces
//!
//! - Who authenticates [`Hello`]? B proposes peer credentials on the socket (`LOCAL_PEERCRED`),
//!   checked by [`SocketGuard`].
//! - Self-demotion on socket loss is a rule for the *daemon* crate, not this one; it is stated here
//!   because the fencing guarantee depends on it.

#![allow(
    clippy::todo,
    clippy::needless_pass_by_value,
    dead_code,
    unused_variables,
    reason = "architecture proposal: bodies are intentionally `todo!()`, see the crate docs"
)]

mod arbiter;
mod leased;
mod protocol;
mod watch;

pub use arbiter::{Arbiter, ArbiterError, Lease, Mandate};
pub use leased::{LeaseD, LeaseDConfig, LeaseDError};
pub use protocol::{Hello, Reply, Request, Role, RoleView, SocketError, SocketGuard};
pub use watch::{DeathSignal, ProcessIdentity, ProcessWatch, WatchError};
