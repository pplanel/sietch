//! A machine's local system, as the tools reach it.

use std::{
    fmt, io,
    path::{Path, PathBuf},
    time::Duration,
};

use futures::future::BoxFuture;

/// The local system of one machine: its files and its shell.
pub trait LocalSystem: Send + Sync + fmt::Debug {
    /// Where `path` really lands: absolute, with `.` and `..` applied and every symlink followed.
    /// A path that does not exist yet resolves through its nearest existing ancestor.
    ///
    /// # Errors
    /// [`io::Error`] when an existing part of the path cannot be resolved.
    fn resolve(&self, path: &Path) -> BoxFuture<'_, io::Result<PathBuf>>;

    /// The text of the file at `path`.
    ///
    /// # Errors
    /// [`io::Error`] when it cannot be read or is not UTF-8.
    fn read(&self, path: &Path) -> BoxFuture<'_, io::Result<String>>;

    /// Create or replace the file at `path` with `content`.
    ///
    /// # Errors
    /// [`io::Error`] when it cannot be written.
    fn write(&self, path: &Path, content: String) -> BoxFuture<'_, io::Result<()>>;

    /// The entries of the directory at `path`, sorted by name.
    ///
    /// # Errors
    /// [`io::Error`] when it cannot be listed.
    fn list(&self, path: &Path) -> BoxFuture<'_, io::Result<Vec<DirEntry>>>;

    /// The lines holding `pattern` in the text files under `root`, at most `limit` of them.
    ///
    /// # Errors
    /// [`io::Error`] when `root` cannot be walked.
    fn search(
        &self,
        root: &Path,
        pattern: &str,
        limit: usize,
    ) -> BoxFuture<'_, io::Result<Vec<SearchMatch>>>;

    /// Run `command` in a shell, in `cwd`, killing it after `timeout`.
    ///
    /// # Errors
    /// [`io::Error`] when the shell cannot start, or with [`io::ErrorKind::TimedOut`] when the
    /// command outlives `timeout`.
    fn run(
        &self,
        command: &str,
        cwd: &Path,
        timeout: Duration,
    ) -> BoxFuture<'_, io::Result<CommandOutput>>;
}

/// One entry of a directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    /// Its name.
    pub name: String,
    /// Whether it is a directory.
    pub is_dir: bool,
}

/// One line that matched a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchMatch {
    /// The file.
    pub path: String,
    /// The line number, from 1.
    pub line: usize,
    /// The line's text.
    pub text: String,
}

/// What a command printed, and how it ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    /// Its standard output.
    pub stdout: String,
    /// Its standard error.
    pub stderr: String,
    /// Its exit code; `None` when a signal ended it.
    pub exit_code: Option<i32>,
}
