use std::{
    fmt,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use futures::{FutureExt, future::BoxFuture};
use tokio::{
    fs::{File, OpenOptions},
    io::AsyncWriteExt,
};

use crate::HistoryEntry;

/// Where history is written.
pub trait HistoryWriter: Send + Sync + fmt::Debug {
    /// Write `entry`.
    ///
    /// # Errors
    /// [`HistoryError`] when the entry could not be kept.
    fn write(&self, entry: HistoryEntry) -> BoxFuture<'_, Result<(), HistoryError>>;
}

/// Why an entry could not be kept.
#[derive(Debug, thiserror::Error)]
pub enum HistoryError {
    /// The local log could not be opened.
    #[error("could not open the history log at {path}")]
    Open {
        /// The file.
        path: PathBuf,
        /// The cause.
        #[source]
        source: std::io::Error,
    },
    /// The entry could not be encoded.
    #[error("could not encode the history entry")]
    Encode(#[from] serde_json::Error),
    /// The entry could not be written.
    #[error("could not write to the history log")]
    Write(#[from] std::io::Error),
}

/// The daemon's default history: one JSON entry per line, appended to a local file.
#[derive(Debug)]
pub struct LocalHistory {
    file: tokio::sync::Mutex<File>,
}

impl LocalHistory {
    /// The log at `path`, created if missing and appended to otherwise.
    ///
    /// # Errors
    /// [`HistoryError::Open`] when the file cannot be opened for appending.
    pub async fn open(path: impl AsRef<Path>) -> Result<Self, HistoryError> {
        let path = path.as_ref();
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .await
            .map_err(|source| HistoryError::Open {
                path: path.to_owned(),
                source,
            })?;
        Ok(Self {
            file: tokio::sync::Mutex::new(file),
        })
    }
}

impl HistoryWriter for LocalHistory {
    fn write(&self, entry: HistoryEntry) -> BoxFuture<'_, Result<(), HistoryError>> {
        async move {
            let mut line = serde_json::to_vec(&entry)?;
            line.push(b'\n');
            let mut file = self.file.lock().await;
            file.write_all(&line).await?;
            file.flush().await?;
            drop(file);
            Ok(())
        }
        .boxed()
    }
}

/// History kept in memory, for tests.
#[derive(Debug, Default)]
pub struct InMemoryHistory {
    entries: Mutex<Vec<HistoryEntry>>,
}

impl InMemoryHistory {
    /// Every entry written, in order.
    #[must_use]
    pub fn entries(&self) -> Vec<HistoryEntry> {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl HistoryWriter for InMemoryHistory {
    fn write(&self, entry: HistoryEntry) -> BoxFuture<'_, Result<(), HistoryError>> {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(entry);
        futures::future::ready(Ok(())).boxed()
    }
}

#[cfg(test)]
mod tests {
    use sietch_common::{AgentId, QueryId, Timestamp};

    use super::*;
    use crate::HistoryEvent;

    fn read(path: &Path) -> Vec<HistoryEntry> {
        std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[tokio::test]
    async fn local_history_appends_query_and_answer_across_reopens() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        let query = QueryId::random();
        let asked = HistoryEntry {
            query,
            agent: AgentId::Liet,
            at: Timestamp::from_unix_millis(1),
            event: HistoryEvent::Asked {
                text: "who are you?".into(),
            },
        };
        let answered = HistoryEntry {
            query,
            agent: AgentId::Liet,
            at: Timestamp::from_unix_millis(2),
            event: HistoryEvent::Answered {
                text: "Liet.".into(),
            },
        };

        LocalHistory::open(&path)
            .await
            .unwrap()
            .write(asked.clone())
            .await
            .unwrap();
        LocalHistory::open(&path)
            .await
            .unwrap()
            .write(answered.clone())
            .await
            .unwrap();

        assert_eq!(read(&path), vec![asked, answered]);
    }

    #[tokio::test]
    async fn local_history_reports_a_path_it_cannot_open() {
        let dir = tempfile::tempdir().unwrap();
        let result = LocalHistory::open(dir.path().join("missing").join("history.jsonl")).await;
        assert!(matches!(result, Err(HistoryError::Open { .. })));
    }

    #[test]
    fn entries_have_a_stable_wire_shape() {
        let entry = HistoryEntry {
            query: QueryId::random(),
            agent: AgentId::Duncan,
            at: Timestamp::from_unix_millis(3),
            event: HistoryEvent::Failed {
                partial: "Li".into(),
                reason: "cut".into(),
            },
        };
        let json = serde_json::to_value(&entry).unwrap();
        assert_eq!(json["at"], 3);
        assert_eq!(json["event"]["kind"], "failed");
        assert_eq!(json["event"]["partial"], "Li");
    }
}
