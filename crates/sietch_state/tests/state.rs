//! The runtime state through its interface: writes go through one writer, conditional on a
//! version; reads take the current snapshot and can wait for the next.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
#[cfg(feature = "duckdb")]
use sietch_state::DuckDbDurable;
use sietch_state::{Expected, InMemoryDurable, Key, State, StateError};
#[cfg(feature = "duckdb")]
use sietch_storage::{DuckDb, StorageBackend as _};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Session {
    objective: String,
    open: bool,
}

fn key(text: &str) -> anyhow::Result<Key> {
    Ok(Key::parse(text)?)
}

fn session(objective: &str) -> Session {
    Session {
        objective: objective.into(),
        open: true,
    }
}

#[tokio::test]
async fn a_write_is_in_the_next_snapshot_with_its_version() -> anyhow::Result<()> {
    let state = State::start();
    let at = key("session/a")?;
    assert_eq!(state.snapshot().get::<Session>(&at)?, None);

    let version = state
        .put(&at, &session("ship 05"), Expected::Absent)
        .await?;

    assert_eq!(
        state.snapshot().get::<Session>(&at)?,
        Some((session("ship 05"), version))
    );
    Ok(())
}

#[tokio::test]
async fn a_write_against_a_stale_version_is_a_conflict() -> anyhow::Result<()> {
    let state = State::start();
    let at = key("session/a")?;
    let first = state.put(&at, &session("one"), Expected::Absent).await?;
    let second = state.put(&at, &session("two"), Expected::At(first)).await?;
    assert!(second > first);

    assert!(matches!(
        state.put(&at, &session("three"), Expected::At(first)).await,
        Err(StateError::Conflict { .. })
    ));
    assert!(matches!(
        state.put(&at, &session("four"), Expected::Absent).await,
        Err(StateError::Conflict { .. })
    ));
    assert_eq!(
        state.snapshot().get::<Session>(&at)?,
        Some((session("two"), second))
    );
    Ok(())
}

#[tokio::test]
async fn of_two_writers_racing_on_one_version_only_one_wins() -> anyhow::Result<()> {
    let state = State::start();
    let at = key("lease")?;
    let base = state.put(&at, &session("base"), Expected::Absent).await?;
    let (one, other) = (session("one"), session("other"));
    let (one, other) = tokio::join!(
        state.put(&at, &one, Expected::At(base)),
        state.put(&at, &other, Expected::At(base)),
    );
    assert_eq!(usize::from(one.is_ok()) + usize::from(other.is_ok()), 1);
    Ok(())
}

#[tokio::test]
async fn a_reader_wakes_when_the_state_changes() -> anyhow::Result<()> {
    let state = State::start();
    let mut reader = state.clone();
    let at = key("session/a")?;
    let waiting = tokio::spawn(async move {
        reader.changed().await?;
        anyhow::Ok(reader.snapshot().get::<Session>(&at)?.map(|(read, _)| read))
    });
    state
        .put(&key("session/a")?, &session("woken"), Expected::Any)
        .await?;
    assert_eq!(waiting.await??, Some(session("woken")));
    Ok(())
}

#[tokio::test]
async fn deleting_and_listing_by_prefix() -> anyhow::Result<()> {
    let state = State::start();
    state
        .put(&key("session/a")?, &session("a"), Expected::Any)
        .await?;
    let b = state
        .put(&key("session/b")?, &session("b"), Expected::Any)
        .await?;
    state
        .put(&key("queue/x")?, &session("x"), Expected::Any)
        .await?;

    let snapshot = state.snapshot();
    let sessions: Vec<String> = snapshot
        .keys_under(&key("session")?)
        .map(ToString::to_string)
        .collect();
    assert_eq!(sessions, ["session/a", "session/b"]);

    state.delete(&key("session/b")?, Expected::At(b)).await?;
    assert_eq!(state.snapshot().get::<Session>(&key("session/b")?)?, None);
    Ok(())
}

#[test]
fn a_key_is_slash_separated_non_empty_segments() {
    assert!(Key::parse("session/a").is_ok());
    for bad in ["", "/a", "a/", "a//b"] {
        assert!(Key::parse(bad).is_err(), "{bad:?}");
    }
}

#[tokio::test]
async fn deleting_an_absent_key_changes_nothing() -> anyhow::Result<()> {
    let state = State::start();
    let before = state.snapshot();
    state.delete(&key("session/none")?, Expected::Any).await?;
    assert!(Arc::ptr_eq(&before, &state.snapshot()));
    Ok(())
}

#[tokio::test]
async fn a_kept_state_comes_back_after_a_restart() -> anyhow::Result<()> {
    let kept = Arc::new(InMemoryDurable::default());
    let state = State::start_kept(kept.clone()).await?;
    let a = key("queue/a")?;
    let version = state.put(&a, &session("waits"), Expected::Absent).await?;
    state
        .put(&key("queue/b")?, &session("gone"), Expected::Any)
        .await?;
    state.delete(&key("queue/b")?, Expected::Any).await?;
    drop(state);

    let restarted = State::start_kept(kept).await?;
    assert_eq!(
        restarted.snapshot().get::<Session>(&a)?,
        Some((session("waits"), version))
    );
    assert_eq!(restarted.snapshot().get::<Session>(&key("queue/b")?)?, None);
    let next = restarted
        .put(&a, &session("answered"), Expected::At(version))
        .await?;
    assert!(next > version, "versions keep growing after a restart");
    Ok(())
}

#[cfg(feature = "duckdb")]
#[tokio::test]
async fn the_state_is_kept_in_duckdb_across_connections() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let backend = DuckDb::new(dir.path().join("state.duckdb"));
    let a = key("queue/a")?;
    {
        let durable = DuckDbDurable::open(backend.connect().await?).await?;
        let state = State::start_kept(Arc::new(durable)).await?;
        state.put(&a, &session("kept"), Expected::Absent).await?;
    }
    let durable = DuckDbDurable::open(backend.connect().await?).await?;
    let state = State::start_kept(Arc::new(durable)).await?;
    assert_eq!(
        state.snapshot().get::<Session>(&a)?.map(|(value, _)| value),
        Some(session("kept"))
    );
    Ok(())
}

#[tokio::test]
async fn no_version_given_before_a_restart_is_given_again() -> anyhow::Result<()> {
    let kept = Arc::new(InMemoryDurable::default());
    let state = State::start_kept(kept.clone()).await?;
    state
        .put(&key("queue/a")?, &session("kept"), Expected::Absent)
        .await?;
    state
        .put(&key("queue/b")?, &session("gone"), Expected::Absent)
        .await?;
    // The highest version given so far belongs to a key no longer kept.
    let last = state.delete(&key("queue/b")?, Expected::Any).await?;
    drop(state);

    let restarted = State::start_kept(kept).await?;
    let next = restarted
        .put(&key("queue/c")?, &session("new"), Expected::Absent)
        .await?;

    assert!(next > last, "a version is never reused");
    Ok(())
}

#[cfg(feature = "duckdb")]
#[tokio::test]
async fn no_version_given_before_a_restart_is_given_again_in_duckdb() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let backend = DuckDb::new(dir.path().join("state.duckdb"));
    let last = {
        let durable = DuckDbDurable::open(backend.connect().await?).await?;
        let state = State::start_kept(Arc::new(durable)).await?;
        state
            .put(&key("queue/a")?, &session("kept"), Expected::Absent)
            .await?;
        state
            .put(&key("queue/b")?, &session("gone"), Expected::Absent)
            .await?;
        state.delete(&key("queue/b")?, Expected::Any).await?
    };

    let durable = DuckDbDurable::open(backend.connect().await?).await?;
    let restarted = State::start_kept(Arc::new(durable)).await?;
    let next = restarted
        .put(&key("queue/c")?, &session("new"), Expected::Absent)
        .await?;

    assert!(next > last, "a version is never reused");
    Ok(())
}
