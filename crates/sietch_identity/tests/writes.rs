//! Identity writes through the Identity interface (ADR 0005): every change is saved as the next
//! version, then applied; a failed apply leaves the identity as it was; one writer per agent.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use futures::future::BoxFuture;
use sietch_common::{AgentId, Timestamp};
use sietch_identity::{
    DiaryEntry, DiaryError, Identity, IdentityError, IdentityStore, Import, InMemoryIdentityStore,
    Part, StoreError, Version,
};
use sietch_secrets::{AgentKey, InMemorySecrets};

const LIET: AgentId = AgentId::Liet;
const AT: Timestamp = Timestamp::from_unix_millis(1_761_523_200_000);

/// An in-memory store whose applies can be made to fail.
#[derive(Debug, Default)]
struct Flaky {
    inner: InMemoryIdentityStore,
    fail_applies: AtomicBool,
}

impl IdentityStore for Flaky {
    fn read(
        &self,
        agent: AgentId,
        part: Part,
    ) -> BoxFuture<'_, Result<Option<Vec<u8>>, StoreError>> {
        self.inner.read(agent, part)
    }

    fn write(
        &self,
        agent: AgentId,
        part: Part,
        bytes: Vec<u8>,
    ) -> BoxFuture<'_, Result<(), StoreError>> {
        if self.fail_applies.load(Ordering::SeqCst) {
            return Box::pin(async {
                Err(StoreError::Write {
                    path: "flaky".into(),
                    source: std::io::Error::other("disk full"),
                })
            });
        }
        self.inner.write(agent, part, bytes)
    }

    fn write_version(
        &self,
        agent: AgentId,
        part: Part,
        version: u64,
        bytes: Vec<u8>,
    ) -> BoxFuture<'_, Result<(), StoreError>> {
        self.inner.write_version(agent, part, version, bytes)
    }

    fn read_version(
        &self,
        agent: AgentId,
        part: Part,
        version: u64,
    ) -> BoxFuture<'_, Result<Option<Vec<u8>>, StoreError>> {
        self.inner.read_version(agent, part, version)
    }

    fn versions(&self, agent: AgentId, part: Part) -> BoxFuture<'_, Result<Vec<u64>, StoreError>> {
        self.inner.versions(agent, part)
    }
}

async fn liet() -> anyhow::Result<(Identity, Arc<Flaky>)> {
    let store = Arc::new(Flaky::default());
    let secrets = InMemorySecrets::default().with(LIET, &AgentKey::generate());
    let identity = Identity::new(store.clone(), Arc::new(secrets));
    identity
        .import(
            LIET,
            Import {
                core: "I am Liet.".into(),
                diary: "# Moments".into(),
            },
        )
        .await?;
    Ok((identity, store))
}

fn entry(text: &str) -> anyhow::Result<DiaryEntry> {
    Ok(DiaryEntry::new(text, "Pedro said so in the session")?)
}

#[tokio::test]
async fn a_diary_entry_is_the_next_version_and_can_be_found() -> anyhow::Result<()> {
    let (identity, _) = liet().await?;
    let version = identity
        .write_diary(LIET, entry("We shipped the storage ticket.")?, AT)
        .await?;
    assert_eq!(version, Version(2));
    let found = identity.search_diary(LIET, "SHIPPED storage", 5).await?;
    assert_eq!(found.len(), 1);
    assert!(found[0].contains("We shipped the storage ticket."));
    assert!(found[0].contains("Evidence: Pedro said so in the session"));
    assert_eq!(
        identity.search_diary(LIET, "nothing like it", 5).await?,
        Vec::<String>::new()
    );
    Ok(())
}

#[test]
fn an_entry_without_evidence_is_refused() {
    assert_eq!(
        DiaryEntry::new("I felt great.", "  "),
        Err(DiaryError::NoEvidence)
    );
    assert_eq!(DiaryEntry::new(" ", "x"), Err(DiaryError::Blank));
}

#[tokio::test]
async fn concurrent_writes_are_serialized_and_none_is_lost() -> anyhow::Result<()> {
    let (identity, _) = liet().await?;
    let writes = (0..10).map(|n| {
        let identity = identity.clone();
        async move {
            identity
                .write_diary(LIET, DiaryEntry::new(format!("moment n{n}"), "seen")?, AT)
                .await
                .map_err(anyhow::Error::from)
        }
    });
    let versions = futures::future::try_join_all(writes).await?;
    let mut numbers: Vec<u64> = versions.iter().map(|version| version.0).collect();
    numbers.sort_unstable();
    assert_eq!(numbers, (2..=11).collect::<Vec<_>>());
    for n in 0..10 {
        assert_eq!(
            identity
                .search_diary(LIET, &format!("n{n}"), 20)
                .await?
                .len(),
            1,
            "moment {n}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_failed_apply_keeps_the_identity_and_the_next_version() -> anyhow::Result<()> {
    let (identity, store) = liet().await?;
    store.fail_applies.store(true, Ordering::SeqCst);

    let failed = identity.write_core(LIET, "I am someone else.").await;

    assert!(matches!(
        failed,
        Err(IdentityError::Apply {
            version: Version(2),
            ..
        })
    ));
    assert_eq!(identity.core(LIET).await?.as_str(), "I am Liet.");
    assert_eq!(
        identity.core_versions(LIET).await?,
        [Version(1), Version(2)]
    );

    store.fail_applies.store(false, Ordering::SeqCst);
    let next = identity.write_core(LIET, "I am Liet, still.").await?;
    assert_eq!(next, Version(3));
    assert_eq!(identity.core(LIET).await?.as_str(), "I am Liet, still.");
    Ok(())
}

#[tokio::test]
async fn rolling_the_self_back_keeps_every_version() -> anyhow::Result<()> {
    let (identity, _) = liet().await?;
    identity.write_core(LIET, "I am Liet, changed.").await?;

    let rolled = identity.roll_back_core(LIET, Version(1)).await?;

    assert_eq!(rolled, Version(3));
    assert_eq!(identity.core(LIET).await?.as_str(), "I am Liet.");
    assert_eq!(
        identity.core_versions(LIET).await?,
        [Version(1), Version(2), Version(3)]
    );
    assert!(matches!(
        identity.roll_back_core(LIET, Version(9)).await,
        Err(IdentityError::NoVersion { .. })
    ));
    Ok(())
}

#[tokio::test]
async fn an_identity_from_before_versions_keeps_its_current_text_as_the_first() -> anyhow::Result<()>
{
    let store = Arc::new(InMemoryIdentityStore::default());
    let key = AgentKey::generate();
    store
        .write(LIET, Part::Core, key.seal(b"I am the old Liet.")?)
        .await?;
    let identity = Identity::new(
        store.clone(),
        Arc::new(InMemorySecrets::default().with(LIET, &key)),
    );

    identity.write_core(LIET, "I am Liet now.").await?;
    identity.roll_back_core(LIET, Version(1)).await?;

    assert_eq!(identity.core(LIET).await?.as_str(), "I am the old Liet.");
    Ok(())
}
