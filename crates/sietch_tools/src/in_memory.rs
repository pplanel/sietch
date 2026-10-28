//! A machine held in memory, for tests: files only, no symlinks and no shell.

use std::{
    collections::BTreeMap,
    io,
    path::{Component, Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::Duration,
};

use futures::future::{self, BoxFuture, FutureExt as _};

use crate::{CommandOutput, DirEntry, LocalSystem, SearchMatch};

/// A local system whose files live in memory. It has no symlinks, so a path resolves to itself
/// with `.` and `..` applied, and no shell: running a command is an error.
#[derive(Debug, Default)]
pub struct InMemorySystem {
    files: Mutex<BTreeMap<PathBuf, String>>,
}

impl InMemorySystem {
    /// A system holding `files`, by absolute path.
    #[must_use]
    pub fn with_files<'a>(files: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let files = files
            .into_iter()
            .map(|(path, text)| (PathBuf::from(path), text.to_owned()))
            .collect();
        Self {
            files: Mutex::new(files),
        }
    }

    /// The text of the file at `path`, if there is one.
    #[must_use]
    pub fn file(&self, path: &str) -> Option<String> {
        self.files().get(Path::new(path)).cloned()
    }

    fn files(&self) -> std::sync::MutexGuard<'_, BTreeMap<PathBuf, String>> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn not_found(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        format!("{} does not exist", path.display()),
    )
}

impl LocalSystem for InMemorySystem {
    fn resolve(&self, path: &Path) -> BoxFuture<'_, io::Result<PathBuf>> {
        let mut resolved = PathBuf::new();
        for component in path.components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir => {
                    resolved.pop();
                }
                other => resolved.push(other),
            }
        }
        future::ready(Ok(resolved)).boxed()
    }

    fn read(&self, path: &Path) -> BoxFuture<'_, io::Result<String>> {
        let read = self
            .files()
            .get(path)
            .cloned()
            .ok_or_else(|| not_found(path));
        future::ready(read).boxed()
    }

    fn write(&self, path: &Path, content: String) -> BoxFuture<'_, io::Result<()>> {
        self.files().insert(path.to_owned(), content);
        future::ready(Ok(())).boxed()
    }

    fn list(&self, path: &Path) -> BoxFuture<'_, io::Result<Vec<DirEntry>>> {
        let paths: Vec<PathBuf> = self.files().keys().cloned().collect();
        let mut entries = BTreeMap::new();
        for file in &paths {
            if let Ok(rest) = file.strip_prefix(path) {
                let mut parts = rest.components();
                if let Some(first) = parts.next() {
                    let name = first.as_os_str().to_string_lossy().into_owned();
                    entries.insert(name, parts.next().is_some());
                }
            }
        }
        let listed = if entries.is_empty() {
            Err(not_found(path))
        } else {
            Ok(entries
                .into_iter()
                .map(|(name, is_dir)| DirEntry { name, is_dir })
                .collect())
        };
        future::ready(listed).boxed()
    }

    fn search(
        &self,
        root: &Path,
        pattern: &str,
        limit: usize,
    ) -> BoxFuture<'_, io::Result<Vec<SearchMatch>>> {
        let matches = self
            .files()
            .iter()
            .filter(|(path, _)| path.starts_with(root))
            .flat_map(|(path, text)| {
                text.lines()
                    .enumerate()
                    .filter(|(_, line)| line.contains(pattern))
                    .map(|(index, line)| SearchMatch {
                        path: path.display().to_string(),
                        line: index + 1,
                        text: line.to_owned(),
                    })
                    .collect::<Vec<_>>()
            })
            .take(limit)
            .collect();
        future::ready(Ok(matches)).boxed()
    }

    fn run(
        &self,
        _command: &str,
        _cwd: &Path,
        _timeout: Duration,
    ) -> BoxFuture<'_, io::Result<CommandOutput>> {
        future::ready(Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "a machine in memory has no shell",
        )))
        .boxed()
    }
}
