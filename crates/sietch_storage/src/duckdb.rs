//! `DuckDB`: SQL on a local file. The only place the `duckdb` crate appears.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
};

use duckdb::{Connection, types::Value};

use crate::{StorageBackend, StorageError};

const BACKEND: &str = "duckdb";

/// A `DuckDB` database in a local file.
#[derive(Debug, Clone)]
pub struct DuckDb {
    path: PathBuf,
}

impl DuckDb {
    /// The database in the file at `path`, created on the first connect.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

/// An open `DuckDB` database: it runs SQL. `DuckDB` calls block, so each runs on the blocking pool.
#[derive(Debug)]
pub struct DuckDbConnection {
    connection: Arc<Mutex<Connection>>,
}

/// A value going into or coming out of SQL.
#[derive(Debug, Clone, PartialEq)]
pub enum SqlValue {
    /// `NULL`.
    Null,
    /// Any integer column, widened to 64 bits.
    Integer(i64),
    /// Any floating-point column.
    Real(f64),
    /// Text.
    Text(String),
    /// Bytes.
    Blob(Vec<u8>),
}

/// One row of a query's result, in column order.
pub type Row = Vec<SqlValue>;

impl StorageBackend for DuckDb {
    type Connection = DuckDbConnection;

    async fn connect(&self) -> Result<DuckDbConnection, StorageError> {
        let path = self.path.clone();
        let connection = blocking(move || Connection::open(path))
            .await
            .map_err(|source| StorageError::Connect {
                backend: BACKEND,
                source,
            })?;
        Ok(DuckDbConnection {
            connection: Arc::new(Mutex::new(connection)),
        })
    }

    async fn disconnect(&self, connection: DuckDbConnection) -> Result<(), StorageError> {
        // The connection is not `Clone`, so the only other holder of the `Arc` is a call still
        // running on the blocking pool; the database closes when it ends.
        let Ok(connection) = Arc::try_unwrap(connection.connection) else {
            return Ok(());
        };
        let connection = connection
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner);
        blocking(move || connection.close().map_err(|(_, error)| error))
            .await
            .map_err(|source| StorageError::Disconnect {
                backend: BACKEND,
                source,
            })
    }
}

impl DuckDbConnection {
    /// Run the statement `sql` with `params` bound to its `?`s, and return how many rows it
    /// changed.
    ///
    /// # Errors
    /// [`StorageError::Operation`] when `DuckDB` refuses the statement.
    pub async fn execute(
        &self,
        sql: impl Into<String>,
        params: Vec<SqlValue>,
    ) -> Result<usize, StorageError> {
        let sql = sql.into();
        self.run(move |connection| {
            connection.execute(
                &sql,
                duckdb::params_from_iter(params.into_iter().map(Value::from)),
            )
        })
        .await
    }

    /// Run `statements`, each with its parameters, in one transaction: all of them or none.
    ///
    /// # Errors
    /// [`StorageError::Operation`] when `DuckDB` refuses one of them; none is then applied.
    pub async fn execute_all(
        &self,
        statements: Vec<(String, Vec<SqlValue>)>,
    ) -> Result<(), StorageError> {
        self.run(move |connection| {
            connection.execute_batch("BEGIN TRANSACTION")?;
            for (sql, params) in statements {
                if let Err(error) = connection.execute(
                    &sql,
                    duckdb::params_from_iter(params.into_iter().map(Value::from)),
                ) {
                    connection.execute_batch("ROLLBACK")?;
                    return Err(error);
                }
            }
            connection.execute_batch("COMMIT")
        })
        .await
    }

    /// Run the query `sql` with `params` bound to its `?`s, and return its rows.
    ///
    /// # Errors
    /// [`StorageError::Operation`] when `DuckDB` refuses the query.
    pub async fn query(
        &self,
        sql: impl Into<String>,
        params: Vec<SqlValue>,
    ) -> Result<Vec<Row>, StorageError> {
        let sql = sql.into();
        let rows = self
            .run(move |connection| {
                let mut statement = connection.prepare(&sql)?;
                let mut rows = statement.query(duckdb::params_from_iter(
                    params.into_iter().map(Value::from),
                ))?;
                let mut read = Vec::new();
                while let Some(row) = rows.next()? {
                    let columns = row.as_ref().column_count();
                    let values = (0..columns)
                        .map(|column| row.get_ref(column).map(|value| value.to_owned()))
                        .collect::<duckdb::Result<Vec<Value>>>()?;
                    read.push(values);
                }
                Ok(read)
            })
            .await?;
        rows.into_iter()
            .map(|row| row.into_iter().map(SqlValue::try_from).collect())
            .collect::<Result<Vec<Row>, UnsupportedType>>()
            .map_err(|error| StorageError::Operation {
                backend: BACKEND,
                source: Box::new(error),
            })
    }

    /// Run `work` on the connection, on the blocking pool.
    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Connection) -> duckdb::Result<T> + Send + 'static,
    ) -> Result<T, StorageError> {
        let connection = Arc::clone(&self.connection);
        blocking(move || {
            let connection = connection.lock().unwrap_or_else(PoisonError::into_inner);
            work(&connection)
        })
        .await
        .map_err(|source| StorageError::Operation {
            backend: BACKEND,
            source,
        })
    }
}

/// Run `work` on the blocking pool; a task that cannot be joined is an error like any other.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> duckdb::Result<T> + Send + 'static,
) -> Result<T, Box<dyn std::error::Error + Send + Sync>> {
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(Box::new(error)),
        Err(error) => Err(Box::new(error)),
    }
}

impl From<SqlValue> for Value {
    fn from(value: SqlValue) -> Self {
        match value {
            SqlValue::Null => Self::Null,
            SqlValue::Integer(value) => Self::BigInt(value),
            SqlValue::Real(value) => Self::Double(value),
            SqlValue::Text(value) => Self::Text(value),
            SqlValue::Blob(value) => Self::Blob(value),
        }
    }
}

/// A column whose `DuckDB` type has no [`SqlValue`]: dates, decimals, lists and the like. Cast it
/// in the query (to text, for instance) to read it.
#[derive(Debug, thiserror::Error)]
#[error("the column type of {0} has no SqlValue; cast it in the query")]
pub struct UnsupportedType(String);

impl TryFrom<Value> for SqlValue {
    type Error = UnsupportedType;

    fn try_from(value: Value) -> Result<Self, UnsupportedType> {
        Ok(match value {
            Value::Null => Self::Null,
            Value::Boolean(value) => Self::Integer(i64::from(value)),
            Value::TinyInt(value) => Self::Integer(i64::from(value)),
            Value::SmallInt(value) => Self::Integer(i64::from(value)),
            Value::Int(value) => Self::Integer(i64::from(value)),
            Value::BigInt(value) => Self::Integer(value),
            Value::UTinyInt(value) => Self::Integer(i64::from(value)),
            Value::USmallInt(value) => Self::Integer(i64::from(value)),
            Value::UInt(value) => Self::Integer(i64::from(value)),
            Value::Float(value) => Self::Real(f64::from(value)),
            Value::Double(value) => Self::Real(value),
            Value::Text(value) => Self::Text(value),
            Value::Blob(value) => Self::Blob(value),
            other => return Err(UnsupportedType(format!("{other:?}"))),
        })
    }
}
