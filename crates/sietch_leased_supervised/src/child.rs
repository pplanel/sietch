//! The daemon as `LeaseD`'s child process.

use std::{future::Future, path::PathBuf};

/// How to start the daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonCommand {
    /// The daemon executable.
    pub program: PathBuf,
    /// Its arguments.
    pub args: Vec<String>,
}

/// How the child ended, exactly: this is what a parent gets from `waitpid` and a sibling cannot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildExit {
    /// The daemon returned this exit code.
    Code(i32),
    /// The daemon was killed by this signal (SIGKILL, crash).
    Signal(i32),
}

/// A running daemon child. Dropping it must not kill the child; use [`ChildProcess::kill`].
pub trait ChildProcess: Send {
    /// Start the daemon.
    ///
    /// # Errors
    /// [`ChildError::Spawn`] when the executable cannot be started.
    fn spawn(command: &DaemonCommand) -> Result<Self, ChildError>
    where
        Self: Sized;

    /// Resolve when the child ends. Exact: there is no PID reuse window.
    ///
    /// # Errors
    /// [`ChildError::Wait`] when the OS fails the wait itself.
    fn wait(&mut self) -> impl Future<Output = Result<ChildExit, ChildError>> + Send;

    /// Kill the child. Used on step-down so a principal that lost the lease stops writing.
    ///
    /// # Errors
    /// [`ChildError::Kill`] when the signal cannot be delivered.
    fn kill(&mut self) -> impl Future<Output = Result<(), ChildError>> + Send;
}

/// Why a child-process operation failed.
#[derive(Debug, thiserror::Error)]
pub enum ChildError {
    /// The executable could not be started.
    #[error("could not spawn the daemon")]
    Spawn(#[source] std::io::Error),
    /// Waiting for the child failed.
    #[error("could not wait for the daemon")]
    Wait(#[source] std::io::Error),
    /// Killing the child failed.
    #[error("could not kill the daemon")]
    Kill(#[source] std::io::Error),
}
