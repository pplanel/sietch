//! The `DuckDB` backend on a temporary file: its connection runs SQL, and what it wrote is there
//! after a reconnect.

use sietch_storage::{DuckDb, SqlValue, StorageBackend, StorageError};

#[tokio::test]
async fn runs_sql_with_parameters_and_reads_rows_back() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let backend = DuckDb::new(dir.path().join("state.duckdb"));
    let db = backend.connect().await?;

    db.execute(
        "CREATE TABLE notes (id INTEGER, text VARCHAR, body BLOB)",
        vec![],
    )
    .await?;
    let inserted = db
        .execute(
            "INSERT INTO notes VALUES (?, ?, ?), (?, ?, ?)",
            vec![
                SqlValue::Integer(1),
                SqlValue::Text("first".into()),
                SqlValue::Blob(vec![1, 2]),
                SqlValue::Integer(2),
                SqlValue::Null,
                SqlValue::Null,
            ],
        )
        .await?;
    assert_eq!(inserted, 2);

    let rows = db
        .query("SELECT id, text, body FROM notes ORDER BY id", vec![])
        .await?;
    assert_eq!(
        rows,
        [
            vec![
                SqlValue::Integer(1),
                SqlValue::Text("first".into()),
                SqlValue::Blob(vec![1, 2])
            ],
            vec![SqlValue::Integer(2), SqlValue::Null, SqlValue::Null],
        ]
    );
    backend.disconnect(db).await?;
    Ok(())
}

#[tokio::test]
async fn what_was_written_is_there_after_a_reconnect() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let backend = DuckDb::new(dir.path().join("state.duckdb"));
    let db = backend.connect().await?;
    db.execute("CREATE TABLE kept (n BIGINT)", vec![]).await?;
    db.execute("INSERT INTO kept VALUES (?)", vec![SqlValue::Integer(42)])
        .await?;
    backend.disconnect(db).await?;

    let db = backend.connect().await?;
    let rows = db.query("SELECT n FROM kept", vec![]).await?;
    assert_eq!(rows, [vec![SqlValue::Integer(42)]]);
    backend.disconnect(db).await?;
    Ok(())
}

#[tokio::test]
async fn invalid_sql_is_a_typed_error() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let backend = DuckDb::new(dir.path().join("state.duckdb"));
    let db = backend.connect().await?;
    let result = db.query("SELEC nonsense", vec![]).await;
    assert!(
        matches!(
            result,
            Err(StorageError::Operation {
                backend: "duckdb",
                ..
            })
        ),
        "{result:?}"
    );
    Ok(())
}

#[tokio::test]
async fn a_path_that_cannot_be_opened_does_not_connect() {
    let backend = DuckDb::new("/nonexistent/dir/state.duckdb");
    assert!(matches!(
        backend.connect().await,
        Err(StorageError::Connect {
            backend: "duckdb",
            ..
        })
    ));
}

#[tokio::test]
async fn statements_run_together_are_all_undone_when_one_fails() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let backend = DuckDb::new(dir.path().join("state.duckdb"));
    let db = backend.connect().await?;
    db.execute("CREATE TABLE kept (id INTEGER PRIMARY KEY)", vec![])
        .await?;
    db.execute("INSERT INTO kept VALUES (?)", vec![SqlValue::Integer(1)])
        .await?;

    let result = db
        .execute_all(vec![
            (
                "INSERT INTO kept VALUES (?)".to_owned(),
                vec![SqlValue::Integer(2)],
            ),
            (
                "INSERT INTO kept VALUES (?)".to_owned(),
                vec![SqlValue::Integer(1)],
            ),
        ])
        .await;

    assert!(
        matches!(
            result,
            Err(StorageError::Operation {
                backend: "duckdb",
                ..
            })
        ),
        "{result:?}"
    );
    let rows = db.query("SELECT id FROM kept ORDER BY id", vec![]).await?;
    assert_eq!(
        rows,
        [vec![SqlValue::Integer(1)]],
        "the first insert is undone"
    );
    backend.disconnect(db).await?;
    Ok(())
}
