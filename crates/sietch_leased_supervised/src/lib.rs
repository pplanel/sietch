//! # `LeaseD`, proposal A: the supervisor-parent
//!
//! **This crate is a proposal. Every body is `todo!()`; only types, signatures and traits are
//! real.** It exists to be read with `cargo doc --no-deps`.
//!
//! ## The idea in one paragraph
//!
//! `LeaseD` is the **parent** of the daemon. It starts the daemon as a child process, holds the
//! child's handle, and learns of its death by `waitpid` (wrapped by [`ChildProcess::wait`]). A
//! parent receives the exit status of exactly the child it spawned, so there is **no PID reuse
//! window**: "the daemon exited" is certain, not inferred. `LeaseD` is the one process on the
//! machine that talks to the arbiter; the daemon never sees NATS for the lease. This matches ADR
//! 0009: only `LeaseD` acquires, renews and releases; it renews only while the daemon's heartbeat
//! arrives; it releases early only when it *knows* the process is dead.
//!
//! ```text
//!   launchd ──► `LeaseD` (this crate) ──spawn──► daemon (child)
//!                 │  ▲                          │
//!                 │  └── heartbeat / role ◄──── local socket (IPC)
//!                 ▼
//!            Arbiter (NATS `JetStream` stream, expected-last-sequence)
//! ```
//!
//! ## Responsibilities
//!
//! 1. **Spawn and reap** the daemon ([`ChildProcess`]).
//! 2. **Acquire, renew, release** the lease ([`Arbiter`]), gated by the daemon's heartbeat
//!    ([`HeartbeatGate`]).
//! 3. **Publish the role** as a watchable view ([`RoleView`], [`RoleWatch`]) over the IPC
//!    ([`IpcServer`]).
//! 4. **Decide the next principal** by the priority list configured by Pedro ([`Priority`]).
//!
//! ## Trade-offs (read this to evaluate A)
//!
//! | Pro | Con |
//! |---|---|
//! | Exit detection is exact (`waitpid`); no PID reuse | If `LeaseD` dies, its child is orphaned; launchd must kill the process group |
//! | One place owns the process lifecycle and the lease | `LeaseD`, not launchd, now restarts the daemon: this *conflicts* with ADR 0009 ("restarting is launchd's job") unless the restart is only a re-spawn under the same job |
//! | Simple IPC: the child inherits a socketpair, no discovery | Upgrading the daemon binary means `LeaseD` must be re-exec'd or told the new path |
//!
//! ## Open questions this proposal surfaces
//!
//! - ADR 0009's "restarting a dead daemon is launchd's job" and a parent that spawns the daemon
//!   pull in opposite directions. A reads the ADR as: launchd keeps **`LeaseD`** alive, `LeaseD`
//!   re-spawns the daemon.
//! - Fencing across keys is [`Arbiter::fence`]'s contract; whether `JetStream` can honour it is the
//!   spike in ticket 14a.

#![allow(
    clippy::todo,
    clippy::needless_pass_by_value,
    dead_code,
    unused_variables,
    reason = "architecture proposal: bodies are intentionally `todo!()`, see the crate docs"
)]

mod arbiter;
mod child;
mod ipc;
mod leased;

pub use arbiter::{Arbiter, ArbiterError, Fence, Lease, Mandate, Priority};
pub use child::{ChildError, ChildExit, ChildProcess, DaemonCommand};
pub use ipc::{HeartbeatGate, IpcError, IpcServer, Role, RoleView, RoleWatch};
pub use leased::{LeaseD, LeaseDConfig, LeaseDError, Outcome};
