//! OS-level process supervision abstraction.
//!
//! Provides fast detection when the local daemon process terminates (e.g. `SIGKILL`, crash)
//! enabling `LeaseD` to immediately release leadership without waiting for TTL expiry.

use crate::error::SupervisorError;

/// Operating system process identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProcessId(u32);

impl ProcessId {
    /// Wraps a raw OS process identifier.
    #[must_use]
    pub const fn from_raw(pid: u32) -> Self {
        Self(pid)
    }

    /// Returns the raw process identifier.
    #[must_use]
    pub const fn as_raw(self) -> u32 {
        self.0
    }
}

/// Reason and metadata regarding process exit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExitReason {
    /// Process exited normally with a status code.
    Exited(i32),
    /// Process was terminated by an unhandled signal (e.g. `SIGKILL`, `SIGSEGV`).
    Signaled(i32),
    /// Process disappeared or failed health checks without clean exit code.
    Unknown,
}

/// Abstract watcher trait monitoring local daemon process liveness.
pub trait DaemonProcessWatcher: std::fmt::Debug + Send + Sync {
    /// Attaches to the specified daemon PID (e.g. via macOS `kqueue(EVFILT_PROC)`).
    ///
    /// # Errors
    /// Returns [`SupervisorError::ProcessNotFound`] if the process does not exist.
    fn attach(&self, pid: ProcessId) -> Result<(), SupervisorError>;

    /// Polls or blocks until a process death event is detected.
    ///
    /// # Errors
    /// Returns [`SupervisorError`] if the kernel event filter encounters an error.
    fn wait_for_exit(&self, pid: ProcessId) -> Result<ExitReason, SupervisorError>;

    /// Checks whether the target process is still running without blocking.
    ///
    /// # Errors
    /// Returns [`SupervisorError`] if querying process status fails.
    fn is_alive(&self, pid: ProcessId) -> Result<bool, SupervisorError>;
}
