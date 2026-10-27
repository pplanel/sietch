//! The NATS backend against a local `nats-server` with `JetStream`: its connection opens KV buckets
//! whose writes can be conditional on a revision and whose changes can be watched.

use futures::StreamExt as _;
use sietch_storage::{Change, Nats, StorageBackend, StorageError};
use test_support::LocalServer;

#[tokio::test]
async fn puts_gets_and_deletes_with_revisions() -> anyhow::Result<()> {
    let server = LocalServer::nats()?;
    let backend = Nats::new(server.address());
    let nats = backend.connect().await?;
    let kv = nats.kv("state").await?;

    assert_eq!(kv.get("note").await?, None);
    let first = kv.put("note", b"first".to_vec()).await?;
    let read = kv.get("note").await?;
    assert_eq!(read, Some((b"first".to_vec(), first)));
    kv.delete("note").await?;
    assert_eq!(kv.get("note").await?, None);

    backend.disconnect(nats).await?;
    Ok(())
}

#[tokio::test]
async fn a_write_conditional_on_an_old_revision_is_a_conflict() -> anyhow::Result<()> {
    let server = LocalServer::nats()?;
    let backend = Nats::new(server.address());
    let nats = backend.connect().await?;
    let kv = nats.kv("state").await?;

    let created = kv.create("lease", b"a".to_vec()).await?;
    assert!(matches!(
        kv.create("lease", b"b".to_vec()).await,
        Err(StorageError::Conflict { .. })
    ));
    let updated = kv.update("lease", b"b".to_vec(), created).await?;
    assert!(updated > created);
    assert!(matches!(
        kv.update("lease", b"c".to_vec(), created).await,
        Err(StorageError::Conflict { .. })
    ));
    assert_eq!(kv.get("lease").await?, Some((b"b".to_vec(), updated)));
    Ok(())
}

#[tokio::test]
async fn watching_a_prefix_sees_writes_from_another_connection() -> anyhow::Result<()> {
    let server = LocalServer::nats()?;
    let backend = Nats::new(server.address());
    let watcher = backend.connect().await?.kv("state").await?;
    let writer = backend.connect().await?.kv("state").await?;

    let mut changes = watcher.watch("session.>").await?;
    let revision = writer.put("session.a", b"open".to_vec()).await?;
    writer.put("other.b", b"ignored".to_vec()).await?;
    writer.delete("session.a").await?;

    assert_eq!(
        changes.next().await.transpose()?,
        Some(Change::Put {
            key: "session.a".into(),
            value: b"open".to_vec(),
            revision,
        })
    );
    assert!(matches!(
        changes.next().await.transpose()?,
        Some(Change::Deleted { key, .. }) if key == "session.a"
    ));
    Ok(())
}
