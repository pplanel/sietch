//! The Valkey backend against a local `valkey-server`: its connection gets, sets and deletes keys.

use sietch_storage::{StorageBackend, StorageError, Valkey};
use test_support::LocalServer;

#[tokio::test]
async fn sets_gets_and_deletes_keys() -> anyhow::Result<()> {
    let server = LocalServer::valkey()?;
    let backend = Valkey::new(server.address());
    let kv = backend.connect().await?;

    assert_eq!(kv.get("missing").await?, None);
    kv.set("note", b"first".to_vec()).await?;
    assert_eq!(kv.get("note").await?, Some(b"first".to_vec()));
    kv.set("note", b"second".to_vec()).await?;
    assert_eq!(kv.get("note").await?, Some(b"second".to_vec()));
    assert!(kv.delete("note").await?);
    assert!(!kv.delete("note").await?);
    assert_eq!(kv.get("note").await?, None);

    backend.disconnect(kv).await?;
    Ok(())
}

#[tokio::test]
async fn two_connections_see_the_same_data() -> anyhow::Result<()> {
    let server = LocalServer::valkey()?;
    let backend = Valkey::new(server.address());
    let one = backend.connect().await?;
    let other = backend.connect().await?;
    one.set("shared", b"x".to_vec()).await?;
    assert_eq!(other.get("shared").await?, Some(b"x".to_vec()));
    Ok(())
}

#[tokio::test]
async fn nobody_listening_does_not_connect() -> anyhow::Result<()> {
    let address = LocalServer::valkey()?.address();
    // The server above is dropped, so nothing listens there any more.
    let backend = Valkey::new(address);
    assert!(matches!(
        backend.connect().await,
        Err(StorageError::Connect {
            backend: "valkey",
            ..
        })
    ));
    Ok(())
}
