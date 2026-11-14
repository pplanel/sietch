//! Where the runtime state is kept so it outlives the daemon: every write is saved before it is
//! seen.

use std::{
    collections::BTreeMap,
    error::Error,
    fmt,
    sync::{Mutex, PoisonError},
};

use futures::future::{self, BoxFuture, FutureExt as _};
use sietch_storage::StorageError;
#[cfg(feature = "duckdb")]
use sietch_storage::{DuckDbConnection, SqlValue};

use crate::{Key, Version};

/// One value kept: its key, its version and its stored form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    /// The key.
    pub key: Key,
    /// Its version.
    pub version: Version,
    /// The value, as stored.
    pub value: Vec<u8>,
}

/// What a place keeps: the values, and the last version ever given, removals included, so no
/// version is given twice after a restart.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Loaded {
    /// Every value kept.
    pub stored: Vec<Stored>,
    /// The last version given.
    pub last: Version,
}

/// Where the state is kept between runs.
pub trait Durable: Send + Sync + fmt::Debug {
    /// Every value kept, and the last version given. A row that does not read back fails the
    /// whole load, so a daemon never starts from a state it cannot fully read.
    ///
    /// # Errors
    /// [`DurableError`] when the place cannot be read.
    fn load(&self) -> BoxFuture<'_, Result<Loaded, DurableError>>;

    /// Keep `value` at `key`, at `version`, which becomes the last version given; `None` removes
    /// the key.
    ///
    /// # Errors
    /// [`DurableError`] when the place cannot be written; the write is then not applied.
    fn save<'a>(
        &'a self,
        key: &'a Key,
        version: Version,
        value: Option<&'a [u8]>,
    ) -> BoxFuture<'a, Result<(), DurableError>>;
}

/// Why the state could not be kept or read back.
#[derive(Debug, thiserror::Error)]
#[error("the runtime state could not be kept")]
pub struct DurableError(#[source] Box<dyn Error + Send + Sync>);

impl From<StorageError> for DurableError {
    fn from(error: StorageError) -> Self {
        Self(Box::new(error))
    }
}

/// The state kept in memory, for tests: share it between two states to play a restart.
#[derive(Debug, Default)]
pub struct InMemoryDurable {
    rows: Mutex<(Rows, Version)>,
}

/// The values kept in memory, with their versions.
type Rows = BTreeMap<Key, (Version, Vec<u8>)>;

impl Durable for InMemoryDurable {
    fn load(&self) -> BoxFuture<'_, Result<Loaded, DurableError>> {
        let rows = self.rows.lock().unwrap_or_else(PoisonError::into_inner);
        let loaded = Loaded {
            stored: rows
                .0
                .iter()
                .map(|(key, (version, value))| Stored {
                    key: key.clone(),
                    version: *version,
                    value: value.clone(),
                })
                .collect(),
            last: rows.1,
        };
        drop(rows);
        future::ready(Ok(loaded)).boxed()
    }

    fn save<'a>(
        &'a self,
        key: &'a Key,
        version: Version,
        value: Option<&'a [u8]>,
    ) -> BoxFuture<'a, Result<(), DurableError>> {
        let mut rows = self.rows.lock().unwrap_or_else(PoisonError::into_inner);
        match value {
            Some(value) => {
                rows.0.insert(key.clone(), (version, value.to_vec()));
            }
            None => {
                rows.0.remove(key);
            }
        }
        rows.1 = rows.1.max(version);
        drop(rows);
        future::ready(Ok(())).boxed()
    }
}

/// The state kept in a `DuckDB` table, `runtime_state(key, version, value)`.
#[cfg(feature = "duckdb")]
#[derive(Debug)]
pub struct DuckDbDurable {
    db: DuckDbConnection,
}

#[cfg(feature = "duckdb")]
impl DuckDbDurable {
    /// The state kept through `db`, creating its table if needed.
    ///
    /// # Errors
    /// [`DurableError`] when the table cannot be created.
    pub async fn open(db: DuckDbConnection) -> Result<Self, DurableError> {
        db.execute(
            "CREATE TABLE IF NOT EXISTS runtime_state \
             (key VARCHAR PRIMARY KEY, version BIGINT NOT NULL, value BLOB NOT NULL)",
            vec![],
        )
        .await?;
        db.execute(
            "CREATE TABLE IF NOT EXISTS runtime_state_last \
             (id INTEGER PRIMARY KEY, version BIGINT NOT NULL)",
            vec![],
        )
        .await?;
        Ok(Self { db })
    }
}

/// A row that does not read back as a kept value or a version: the tables were changed by hand.
#[cfg(feature = "duckdb")]
#[derive(Debug, thiserror::Error)]
#[error("a runtime_state row does not read back as a kept value or a version")]
struct BadRow;

#[cfg(feature = "duckdb")]
impl Durable for DuckDbDurable {
    fn load(&self) -> BoxFuture<'_, Result<Loaded, DurableError>> {
        async move {
            let last = self
                .db
                .query("SELECT max(version) FROM runtime_state_last", vec![])
                .await?;
            let last = match last.first().map(Vec::as_slice) {
                Some([SqlValue::Integer(last)]) => {
                    Version(u64::try_from(*last).map_err(|error| DurableError(Box::new(error)))?)
                }
                // An empty table: nothing was ever written.
                Some([SqlValue::Null]) | None => Version(0),
                Some(_) => return Err(DurableError(Box::new(BadRow))),
            };
            let rows = self
                .db
                .query("SELECT key, version, value FROM runtime_state", vec![])
                .await?;
            rows.into_iter()
                .map(|row| match row.as_slice() {
                    [
                        SqlValue::Text(key),
                        SqlValue::Integer(version),
                        SqlValue::Blob(value),
                    ] => {
                        let key = Key::parse(key).map_err(|error| DurableError(Box::new(error)))?;
                        let version = u64::try_from(*version)
                            .map_err(|error| DurableError(Box::new(error)))?;
                        Ok(Stored {
                            key,
                            version: Version(version),
                            value: value.clone(),
                        })
                    }
                    _ => Err(DurableError(Box::new(BadRow))),
                })
                .collect::<Result<Vec<_>, _>>()
                .map(|stored| Loaded { stored, last })
        }
        .boxed()
    }

    fn save<'a>(
        &'a self,
        key: &'a Key,
        version: Version,
        value: Option<&'a [u8]>,
    ) -> BoxFuture<'a, Result<(), DurableError>> {
        async move {
            let text = SqlValue::Text(key.as_str().to_owned());
            let number = i64::try_from(version.0).map_err(|error| DurableError(Box::new(error)))?;
            let row = match value {
                Some(value) => (
                    "INSERT OR REPLACE INTO runtime_state VALUES (?, ?, ?)".to_owned(),
                    vec![
                        text,
                        SqlValue::Integer(number),
                        SqlValue::Blob(value.to_vec()),
                    ],
                ),
                None => (
                    "DELETE FROM runtime_state WHERE key = ?".to_owned(),
                    vec![text],
                ),
            };
            // The row and the last version go together, or neither does.
            self.db
                .execute_all(vec![
                    row,
                    (
                        "INSERT OR REPLACE INTO runtime_state_last VALUES (1, ?)".to_owned(),
                        vec![SqlValue::Integer(number)],
                    ),
                ])
                .await?;
            Ok(())
        }
        .boxed()
    }
}
