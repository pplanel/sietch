//! The daemon's own machine, reached in process.

use std::{
    io,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use futures::future::{BoxFuture, FutureExt as _};

use crate::{CommandOutput, DirEntry, LocalSystem, SearchMatch};

/// Directories a search never enters: build output and dependencies, not the agent's work.
const SKIPPED: &[&str] = &["target", "node_modules"];

/// The local system of the machine the daemon runs on.
#[derive(Debug, Clone, Copy, Default)]
pub struct LocalMachine;

impl LocalSystem for LocalMachine {
    fn read(&self, path: &Path) -> BoxFuture<'_, io::Result<String>> {
        tokio::fs::read_to_string(path.to_owned()).boxed()
    }

    fn write(&self, path: &Path, content: String) -> BoxFuture<'_, io::Result<()>> {
        let path = path.to_owned();
        async move {
            if let Some(parent) = path.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            tokio::fs::write(path, content).await
        }
        .boxed()
    }

    fn list(&self, path: &Path) -> BoxFuture<'_, io::Result<Vec<DirEntry>>> {
        let path = path.to_owned();
        async move {
            let mut read = tokio::fs::read_dir(path).await?;
            let mut entries = Vec::new();
            while let Some(entry) = read.next_entry().await? {
                entries.push(DirEntry {
                    name: entry.file_name().to_string_lossy().into_owned(),
                    is_dir: entry.file_type().await?.is_dir(),
                });
            }
            entries.sort_by(|a, b| a.name.cmp(&b.name));
            Ok(entries)
        }
        .boxed()
    }

    fn search(
        &self,
        root: &Path,
        pattern: &str,
        limit: usize,
    ) -> BoxFuture<'_, io::Result<Vec<SearchMatch>>> {
        let root = root.to_owned();
        let pattern = pattern.to_owned();
        async move {
            let mut matches = Vec::new();
            let mut pending = vec![root];
            while let Some(path) = pending.pop() {
                if tokio::fs::metadata(&path).await?.is_dir() {
                    let mut read = tokio::fs::read_dir(&path).await?;
                    let mut children = Vec::new();
                    while let Some(entry) = read.next_entry().await? {
                        let name = entry.file_name().to_string_lossy().into_owned();
                        if !name.starts_with('.') && !SKIPPED.contains(&name.as_str()) {
                            children.push(entry.path());
                        }
                    }
                    children.sort();
                    pending.extend(children.into_iter().rev());
                } else {
                    search_file(&path, &pattern, limit, &mut matches).await;
                }
                if matches.len() >= limit {
                    break;
                }
            }
            Ok(matches)
        }
        .boxed()
    }

    fn run(
        &self,
        command: &str,
        cwd: &Path,
        timeout: Duration,
    ) -> BoxFuture<'_, io::Result<CommandOutput>> {
        let mut shell = tokio::process::Command::new("sh");
        shell
            .arg("-c")
            .arg(command)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        async move {
            let output = tokio::time::timeout(timeout, shell.output())
                .await
                .map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::TimedOut,
                        format!("the command ran longer than {timeout:?}"),
                    )
                })??;
            Ok(CommandOutput {
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                exit_code: output.status.code(),
            })
        }
        .boxed()
    }
}

/// Add the lines of `path` holding `pattern` to `matches`, up to `limit`. A file that is not
/// UTF-8 text is not searched.
async fn search_file(path: &PathBuf, pattern: &str, limit: usize, matches: &mut Vec<SearchMatch>) {
    let Ok(text) = tokio::fs::read_to_string(path).await else {
        return;
    };
    for (index, line) in text.lines().enumerate() {
        if matches.len() >= limit {
            return;
        }
        if line.contains(pattern) {
            matches.push(SearchMatch {
                path: path.display().to_string(),
                line: index + 1,
                text: line.to_owned(),
            });
        }
    }
}
