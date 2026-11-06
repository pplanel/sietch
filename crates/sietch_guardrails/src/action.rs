//! What an agent wants to do, as the guardrails see it.

use std::{
    fmt,
    path::{Component, Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// An action an agent asks to take: on a machine's local system, or out loud.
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
    /// Say something aloud, in the agent's voice.
    Speak {
        /// The words.
        text: String,
    },
}

/// The kinds of action, as rules name them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionKind {
    /// [`Action::Read`].
    Read,
    /// [`Action::Write`].
    Write,
    /// [`Action::List`].
    List,
    /// [`Action::Search`].
    Search,
    /// [`Action::Run`].
    Run,
    /// [`Action::Speak`].
    Speak,
}

impl fmt::Display for ActionKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::List => "list",
            Self::Search => "search",
            Self::Run => "run",
            Self::Speak => "speak",
        })
    }
}

impl Action {
    /// The path the action touches (for `Run`, the directory it runs in), lexically normalized:
    /// `.` dropped and `..` applied. The tools hand the guardrails paths with symlinks already
    /// resolved, so this is where the action really lands. `Speak` touches no path.
    #[must_use]
    pub fn path(&self) -> Option<PathBuf> {
        let path = match self {
            Self::Read { path }
            | Self::Write { path }
            | Self::List { path }
            | Self::Search { path } => path,
            Self::Run { cwd, .. } => cwd,
            Self::Speak { .. } => return None,
        };
        Some(normalize(path))
    }

    /// The command line, for a `Run`.
    #[must_use]
    pub fn command(&self) -> Option<&str> {
        match self {
            Self::Run { command, .. } => Some(command),
            Self::Read { .. }
            | Self::Write { .. }
            | Self::List { .. }
            | Self::Search { .. }
            | Self::Speak { .. } => None,
        }
    }

    /// Its kind.
    #[must_use]
    pub const fn kind(&self) -> ActionKind {
        match self {
            Self::Read { .. } => ActionKind::Read,
            Self::Write { .. } => ActionKind::Write,
            Self::List { .. } => ActionKind::List,
            Self::Search { .. } => ActionKind::Search,
            Self::Run { .. } => ActionKind::Run,
            Self::Speak { .. } => ActionKind::Speak,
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
