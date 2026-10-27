//! What an agent wants to do, as the guardrails see it.

use std::path::{Component, Path, PathBuf};

/// An action an agent asks to take on a machine's local system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Read a file.
    Read {
        /// The file.
        path: PathBuf,
    },
    /// Create or replace a file, or edit it in place.
    Write {
        /// The file.
        path: PathBuf,
    },
    /// List a directory.
    List {
        /// The directory.
        path: PathBuf,
    },
    /// Search the files under a directory.
    Search {
        /// The directory.
        path: PathBuf,
    },
    /// Run a shell command.
    Run {
        /// The command line, as the shell receives it.
        command: String,
        /// The directory it runs in.
        cwd: PathBuf,
    },
}

impl Action {
    /// The paths the action touches, lexically normalized: `.` dropped and `..` applied.
    #[must_use]
    pub fn paths(&self) -> Vec<PathBuf> {
        let path = match self {
            Self::Read { path }
            | Self::Write { path }
            | Self::List { path }
            | Self::Search { path } => path,
            Self::Run { cwd, .. } => cwd,
        };
        vec![normalize(path)]
    }

    /// The command line, for a `Run`.
    #[must_use]
    pub fn command(&self) -> Option<&str> {
        match self {
            Self::Run { command, .. } => Some(command),
            Self::Read { .. } | Self::Write { .. } | Self::List { .. } | Self::Search { .. } => {
                None
            }
        }
    }

    /// The name rules use for this kind of action.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Read { .. } => "read",
            Self::Write { .. } => "write",
            Self::List { .. } => "list",
            Self::Search { .. } => "search",
            Self::Run { .. } => "run",
        }
    }
}

/// `path` with `.` dropped and `..` applied, without touching the file system. A relative path
/// stays relative, so no rule written for absolute paths matches it.
fn normalize(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normal.pop();
            }
            other => normal.push(other),
        }
    }
    normal
}
