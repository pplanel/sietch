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

use crate::CallRecord;

/// Where call records are kept.
pub trait Ledger: Send + Sync + fmt::Debug {
    /// Append `record`.
    ///
    /// # Errors
    /// [`LedgerError`] when the record could not be kept.
    fn append(&self, record: CallRecord) -> BoxFuture<'_, Result<(), LedgerError>>;
}

/// Why a record could not be kept.
#[derive(Debug, thiserror::Error)]
pub enum LedgerError {
    /// The local ledger file could not be opened.
    #[error("could not open the ledger at {path}")]
    Open {
        /// The file.
        path: PathBuf,
        /// The cause.
        #[source]
        source: std::io::Error,
    },
    /// The record could not be encoded.
    #[error("could not encode the call record")]
    Encode(#[from] serde_json::Error),
    /// The record could not be written.
    #[error("could not write to the ledger")]
    Write(#[from] std::io::Error),
}

/// The default ledger: one JSON record per line, appended to a local file.
#[derive(Debug)]
pub struct LocalLedger {
    file: tokio::sync::Mutex<File>,
}

impl LocalLedger {
    /// The ledger at `path`, created if missing and appended to otherwise.
    ///
    /// # Errors
    /// [`LedgerError::Open`] when the file cannot be opened for appending.
    pub async fn open(path: impl AsRef<Path>) -> Result<Self, LedgerError> {
        let path = path.as_ref();
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .await
            .map_err(|source| LedgerError::Open {
                path: path.to_owned(),
                source,
            })?;
        Ok(Self {
            file: tokio::sync::Mutex::new(file),
        })
    }
}

impl Ledger for LocalLedger {
    fn append(&self, record: CallRecord) -> BoxFuture<'_, Result<(), LedgerError>> {
        async move {
            let mut line = serde_json::to_vec(&record)?;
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

/// A ledger kept in memory, for tests.
#[derive(Debug, Default)]
pub struct InMemoryLedger {
    records: Mutex<Vec<CallRecord>>,
}

impl InMemoryLedger {
    /// Every record appended, in order.
    #[must_use]
    pub fn records(&self) -> Vec<CallRecord> {
        self.records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Ledger for InMemoryLedger {
    fn append(&self, record: CallRecord) -> BoxFuture<'_, Result<(), LedgerError>> {
        self.records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(record);
        futures::future::ready(Ok(())).boxed()
    }
}

#[cfg(test)]
mod tests {
    use sietch_common::{AgentId, QueryId, Timestamp};
    use sietch_model::{ModelId, Usage};

    use super::*;
    use crate::Cost;

    fn record(reasoning: &str) -> CallRecord {
        CallRecord {
            query: QueryId::random(),
            agent: AgentId::Thufir,
            session: None,
            at: Timestamp::from_unix_millis(7),
            model: ModelId::parse("m").unwrap(),
            usage: Usage {
                input_tokens: 1,
                output_tokens: 2,
                cache_read_tokens: 3,
                cache_write_tokens: 4,
            },
            cost: Cost::default(),
            reasoning: reasoning.into(),
        }
    }

    fn read(path: &Path) -> Vec<CallRecord> {
        std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[tokio::test]
    async fn local_ledger_appends_one_record_per_line_across_reopens() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ledger.jsonl");
        let (first, second) = (record("first"), record("second"));

        LocalLedger::open(&path)
            .await
            .unwrap()
            .append(first.clone())
            .await
            .unwrap();
        LocalLedger::open(&path)
            .await
            .unwrap()
            .append(second.clone())
            .await
            .unwrap();

        assert_eq!(read(&path), vec![first, second]);
    }

    #[tokio::test]
    async fn local_ledger_reports_a_path_it_cannot_open() {
        let dir = tempfile::tempdir().unwrap();
        let result = LocalLedger::open(dir.path().join("missing").join("ledger.jsonl")).await;
        assert!(matches!(result, Err(LedgerError::Open { .. })));
    }
}
