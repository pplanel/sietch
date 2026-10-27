//! The daemon core: what the daemon does, as an in-process interface with no transport in it
//! (ADR 0010). A transport translates a protocol into calls on [`Daemon`].

mod daemon;
mod served;

pub use daemon::{Daemon, DaemonError};
pub use served::{Served, ServedError};
