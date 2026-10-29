//! Watching a process `LeaseD` did not start.

use std::future::Future;

use sietch_common::Timestamp;

/// A process, unambiguously: its pid **and** when it started.
///
/// A bare pid can be recycled; the pair cannot (in practice). Two identities are the same
/// process only if both fields match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProcessIdentity {
    /// The OS process id.
    pub pid: u32,
    /// The process start time as the OS reports it.
    pub started_at: Timestamp,
}

/// Why `LeaseD` concluded the daemon is gone. Any one is enough to react (ADR 0009).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeathSignal {
    /// kqueue reported `NOTE_EXIT` for the watched identity.
    Exited,
    /// The pid is alive but its start time changed: it was recycled, the original is gone.
    Recycled,
    /// The IPC socket closed.
    SocketClosed,
    /// No heartbeat within the timeout: dead or hung. The lease is *not* released early for
    /// this one; it is only left to lapse.
    HeartbeatSilent,
}

impl DeathSignal {
    /// Whether the process is **known** dead, so the lease may be released early.
    ///
    /// `HeartbeatSilent` is `false`: a hung process may still wake and write.
    #[must_use]
    pub const fn is_confirmed(self) -> bool {
        todo!()
    }
}

/// Watches one process by identity (kqueue on macOS).
pub trait ProcessWatch: Send {
    /// Arm the watch on `identity` and wait for the first death signal.
    ///
    /// After arming, re-reads the identity once; a mismatch yields [`DeathSignal::Recycled`]
    /// immediately, which closes the window between hello and watch.
    ///
    /// # Errors
    /// [`WatchError::Arm`] when the OS refuses the watch.
    fn until_dead(
        &mut self,
        identity: ProcessIdentity,
    ) -> impl Future<Output = Result<DeathSignal, WatchError>> + Send;
}

/// Why a process watch failed.
#[derive(Debug, thiserror::Error)]
pub enum WatchError {
    /// The OS refused to arm the watch.
    #[error("could not watch the process")]
    Arm(#[source] std::io::Error),
}
