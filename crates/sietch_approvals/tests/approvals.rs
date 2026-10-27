//! The approval queue through its interface: ask, alert, answer from anywhere, survive a restart.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use futures::future::BoxFuture;
use sietch_approvals::{Answer, ApprovalError, Approvals, InMemoryNotifier, Kind};
use sietch_common::{AgentId, FixedClock, Timestamp};
use sietch_state::{Durable, DurableError, InMemoryDurable, Key, Loaded, State, Version};

const TIMEOUT: Duration = Duration::from_secs(60);

fn approvals(state: State, notifier: Arc<InMemoryNotifier>) -> Approvals {
    Approvals::new(
        state,
        notifier,
        Arc::new(FixedClock::at(Timestamp::from_unix_millis(0))),
        TIMEOUT,
    )
}

/// Ask in the background, and wait until the approval is in the queue.
async fn asking(
    queue: &Approvals,
) -> anyhow::Result<(
    tokio::task::JoinHandle<Result<Answer, ApprovalError>>,
    String,
)> {
    let asker = queue.clone();
    let task = tokio::spawn(async move {
        asker
            .ask(
                AgentId::Liet,
                "shell `git push`".into(),
                "pushing is Pedro's call".into(),
            )
            .await
    });
    for _ in 0..100 {
        if let Some(approval) = queue.pending()?.first() {
            return Ok((task, approval.id.to_string()));
        }
        tokio::task::yield_now().await;
    }
    anyhow::bail!("the approval never entered the queue")
}

#[tokio::test(start_paused = true)]
async fn an_approval_waits_alerts_pedro_and_resumes_on_yes() -> anyhow::Result<()> {
    let notifier = Arc::new(InMemoryNotifier::default());
    let queue = approvals(State::start(), notifier.clone());

    let (task, id) = asking(&queue).await?;
    assert_eq!(notifier.sent().len(), 1);
    assert_eq!(notifier.sent()[0].what, "shell `git push`");
    assert!(!task.is_finished());

    let from_another_client = queue.clone();
    from_another_client
        .answer(sietch_approvals::ApprovalId::parse(&id)?, true, None)
        .await?;

    assert_eq!(task.await??, Answer::Approved);
    assert_eq!(queue.pending()?, Vec::new());
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_no_comes_back_with_its_reason_and_cannot_be_answered_twice() -> anyhow::Result<()> {
    let queue = approvals(State::start(), Arc::default());
    let (task, id) = asking(&queue).await?;
    let id = sietch_approvals::ApprovalId::parse(&id)?;

    queue
        .answer(id, false, Some("not on Fridays".into()))
        .await?;

    assert_eq!(task.await??, Answer::Refused("not on Fridays".into()));
    assert!(matches!(
        queue.answer(id, true, None).await,
        Err(ApprovalError::AlreadyAnswered(_))
    ));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn without_an_answer_in_time_the_asker_stops_waiting() -> anyhow::Result<()> {
    let queue = approvals(State::start(), Arc::default());
    let answer = queue
        .ask(
            AgentId::Liet,
            "write /etc/hosts".into(),
            "outside the project".into(),
        )
        .await?;
    assert_eq!(answer, Answer::TimedOut);
    assert_eq!(queue.pending()?, Vec::new(), "a yes now would run nothing");
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn the_queue_survives_a_restart() -> anyhow::Result<()> {
    let kept = Arc::new(InMemoryDurable::default());
    let queue = approvals(State::start_kept(kept.clone()).await?, Arc::default());
    let (task, id) = asking(&queue).await?;
    task.abort();
    drop(queue);

    let restarted = approvals(State::start_kept(kept).await?, Arc::default());
    let pending = restarted.pending()?;
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id.to_string(), id);

    // Nobody waits for that action after a restart: it expires, and a yes is refused.
    assert_eq!(restarted.expire_waiting_actions().await?, 1);
    assert!(matches!(
        restarted
            .answer(sietch_approvals::ApprovalId::parse(&id)?, true, None)
            .await,
        Err(ApprovalError::Expired(_))
    ));
    Ok(())
}

#[tokio::test]
async fn an_unknown_id_is_not_found() -> anyhow::Result<()> {
    let queue = approvals(State::start(), Arc::default());
    assert!(matches!(
        sietch_approvals::ApprovalId::parse("nope"),
        Err(ApprovalError::NotFound(_))
    ));
    let missing = sietch_approvals::ApprovalId::parse("67e55044-10b1-426f-9247-bb680e5fe0c8")?;
    assert!(matches!(
        queue.answer(missing, true, None).await,
        Err(ApprovalError::NotFound(_))
    ));
    Ok(())
}

/// A place that keeps the state in memory until its disk is pulled: from then on, a save brings
/// the state's writer down with it.
#[derive(Debug, Default)]
struct PulledDisk {
    kept: InMemoryDurable,
    pulled: AtomicBool,
}

impl Durable for PulledDisk {
    fn load(&self) -> BoxFuture<'_, Result<Loaded, DurableError>> {
        self.kept.load()
    }

    fn save<'a>(
        &'a self,
        key: &'a Key,
        version: Version,
        value: Option<&'a [u8]>,
    ) -> BoxFuture<'a, Result<(), DurableError>> {
        if self.pulled.load(Ordering::SeqCst) {
            std::panic::resume_unwind(Box::new("the disk was pulled"));
        }
        self.kept.save(key, version, value)
    }
}

#[tokio::test]
async fn expiring_waiting_actions_reports_a_state_that_fails() -> anyhow::Result<()> {
    let disk = Arc::new(PulledDisk::default());
    let queue = approvals(State::start_kept(disk.clone()).await?, Arc::default());
    queue
        .submit(
            Kind::Action,
            Some(AgentId::Liet),
            "shell `git push`".into(),
            "pushing is Pedro's call".into(),
        )
        .await?;

    disk.pulled.store(true, Ordering::SeqCst);

    assert!(matches!(
        queue.expire_waiting_actions().await,
        Err(ApprovalError::State(_))
    ));
    Ok(())
}
