//! The approval queue, in the runtime state under `approvals/`.

use std::{fmt, sync::Arc, time::Duration};

use serde::{Deserialize, Serialize};
use sietch_common::{AgentId, Clock, Timestamp, error_chain};
use sietch_state::{Expected, Key, KeyError, State, StateError};
use uuid::Uuid;

use crate::Notifier;

/// The prefix of every approval's key in the runtime state.
const PREFIX: &str = "approvals";

/// Identifies one approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ApprovalId(Uuid);

impl ApprovalId {
    /// The approval written `text`, as listed.
    ///
    /// # Errors
    /// [`ApprovalError::NotFound`] when `text` is not an approval id.
    pub fn parse(text: &str) -> Result<Self, ApprovalError> {
        Uuid::parse_str(text)
            .map(Self)
            .map_err(|_| ApprovalError::NotFound(text.to_owned()))
    }

    fn key(self) -> Result<Key, ApprovalError> {
        Ok(Key::parse(&format!("{PREFIX}/{}", self.0))?)
    }
}

impl fmt::Display for ApprovalId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Where an approval stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum Status {
    /// Waiting for Pedro.
    Pending,
    /// Pedro said yes.
    Approved,
    /// Pedro said no, and why.
    Refused {
        /// Why.
        reason: String,
    },
    /// Nobody waits for the answer any more: an action whose asker gave up, or whose daemon
    /// restarted. Answering it would run nothing, so it cannot be answered.
    Expired,
}

/// What an approval is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// An action an agent waits to take; it expires when nobody waits for it.
    Action,
    /// A project rule; it waits for Pedro however long it takes.
    ProjectRule,
}

/// Something only Pedro can decide.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    /// Its id.
    pub id: ApprovalId,
    /// What it is about.
    pub kind: Kind,
    /// The agent that asks, when it is an agent.
    pub agent: Option<AgentId>,
    /// What it asks to do.
    pub what: String,
    /// Why it needs Pedro.
    pub why: String,
    /// When it asked.
    pub asked_at: Timestamp,
    /// Where it stands.
    #[serde(flatten)]
    pub status: Status,
}

/// What came of asking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// Pedro said yes.
    Approved,
    /// Pedro said no, and why.
    Refused(String),
    /// Pedro did not answer in time, or nobody waits any more; the approval expires.
    TimedOut,
}

/// Why the queue could not do what was asked.
#[derive(Debug, thiserror::Error)]
pub enum ApprovalError {
    /// No approval has this id.
    #[error("there is no approval {0}")]
    NotFound(String),
    /// The approval was already answered.
    #[error("approval {0} was already answered")]
    AlreadyAnswered(ApprovalId),
    /// Nobody waits for the approval any more, so answering it would run nothing.
    #[error("approval {0} expired: nothing waits for it any more")]
    Expired(ApprovalId),
    /// The runtime state failed.
    #[error("the runtime state failed")]
    State(#[from] StateError),
    /// An approval's key could not be built.
    #[error("invalid approval key")]
    Key(#[from] KeyError),
}

/// The approval queue.
#[derive(Debug, Clone)]
pub struct Approvals {
    state: State,
    notifier: Arc<dyn Notifier>,
    clock: Arc<dyn Clock>,
    timeout: Duration,
}

impl Approvals {
    /// The queue kept in `state`, alerting through `notifier`, dating with `clock`; whoever asks
    /// waits at most `timeout` for the answer.
    #[must_use]
    pub fn new(
        state: State,
        notifier: Arc<dyn Notifier>,
        clock: Arc<dyn Clock>,
        timeout: Duration,
    ) -> Self {
        Self {
            state,
            notifier,
            clock,
            timeout,
        }
    }

    /// Ask Pedro whether `agent` may do `what`, needed because `why`, and wait for the answer.
    ///
    /// # Errors
    /// As [`Self::submit`] and [`Self::wait`].
    pub async fn ask(
        &self,
        agent: AgentId,
        what: String,
        why: String,
    ) -> Result<Answer, ApprovalError> {
        let id = self.submit(Kind::Action, Some(agent), what, why).await?;
        let answer = self.wait(id).await?;
        if answer != Answer::TimedOut {
            return Ok(answer);
        }
        // Nobody will wait any more: expire it, unless Pedro answered at the last moment.
        match self.settle(id, Status::Expired).await {
            Ok(()) => Ok(Answer::TimedOut),
            Err(ApprovalError::AlreadyAnswered(_)) => self.wait(id).await,
            Err(error) => Err(error),
        }
    }

    /// Expire every action still waiting: run when a daemon starts, since no asker survives a
    /// restart. Project rules keep waiting.
    ///
    /// # Errors
    /// [`ApprovalError::State`] when the state fails.
    pub async fn expire_waiting_actions(&self) -> Result<usize, ApprovalError> {
        let mut expired = 0;
        for approval in self.pending()? {
            if approval.kind != Kind::Action {
                continue;
            }
            match self.settle(approval.id, Status::Expired).await {
                Ok(()) => expired += 1,
                // Answered in the meantime: nothing to expire.
                Err(ApprovalError::AlreadyAnswered(_) | ApprovalError::Expired(_)) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(expired)
    }

    /// Put `what`, needed because `why`, in Pedro's queue, on behalf of `agent` if an agent asks,
    /// and alert him; its id. An alert that fails is logged and the approval waits all the same.
    ///
    /// # Errors
    /// [`ApprovalError::State`] when the approval cannot be kept.
    pub async fn submit(
        &self,
        kind: Kind,
        agent: Option<AgentId>,
        what: String,
        why: String,
    ) -> Result<ApprovalId, ApprovalError> {
        let approval = Approval {
            id: ApprovalId(Uuid::new_v4()),
            kind,
            agent,
            what,
            why,
            asked_at: self.clock.now(),
            status: Status::Pending,
        };
        self.state
            .put(&approval.id.key()?, &approval, Expected::Absent)
            .await?;
        if let Err(error) = self.notifier.notify(&approval).await {
            tracing::warn!(id = %approval.id, error = %error_chain(&error), "the approval waits, but Pedro was not alerted");
        }
        Ok(approval.id)
    }

    /// Where approval `id` stands now.
    ///
    /// # Errors
    /// [`ApprovalError::NotFound`] when there is no such approval; [`ApprovalError::State`] when
    /// it cannot be read.
    pub fn status(&self, id: ApprovalId) -> Result<Status, ApprovalError> {
        self.state
            .snapshot()
            .get::<Approval>(&id.key()?)?
            .map(|(approval, _)| approval.status)
            .ok_or_else(|| ApprovalError::NotFound(id.to_string()))
    }

    /// Wait for Pedro's answer to approval `id`, at most the queue's timeout.
    ///
    /// # Errors
    /// [`ApprovalError::NotFound`] when the approval is gone; [`ApprovalError::State`] when the
    /// state fails.
    pub async fn wait(&self, id: ApprovalId) -> Result<Answer, ApprovalError> {
        let mut watching = self.state.clone();
        let wait = async {
            loop {
                // Read, then wait for the next change: a change between the two wakes the wait,
                // since `changed` compares with the last snapshot this handle saw.
                watching.mark_seen();
                match self.status(id)? {
                    Status::Approved => return Ok(Answer::Approved),
                    Status::Refused { reason } => return Ok(Answer::Refused(reason)),
                    Status::Expired => return Ok(Answer::TimedOut),
                    Status::Pending => {}
                }
                watching.changed().await?;
            }
        };
        tokio::time::timeout(self.timeout, wait)
            .await
            .unwrap_or(Ok(Answer::TimedOut))
    }

    /// The approvals waiting for Pedro, oldest first.
    ///
    /// # Errors
    /// [`ApprovalError::State`] when a kept approval cannot be read.
    pub fn pending(&self) -> Result<Vec<Approval>, ApprovalError> {
        let snapshot = self.state.snapshot();
        let prefix = Key::parse(PREFIX)?;
        let mut pending = Vec::new();
        for key in snapshot.keys_under(&prefix) {
            if let Some((approval, _)) = snapshot.get::<Approval>(key)?
                && approval.status == Status::Pending
            {
                pending.push(approval);
            }
        }
        pending.sort_by_key(|approval| approval.asked_at);
        Ok(pending)
    }

    /// Pedro's answer to approval `id`: yes, or no with a reason.
    ///
    /// # Errors
    /// [`ApprovalError::NotFound`] when there is no such approval;
    /// [`ApprovalError::AlreadyAnswered`] when it was answered before;
    /// [`ApprovalError::Expired`] when nothing waits for it any more;
    /// [`ApprovalError::State`] when the answer cannot be kept.
    pub async fn answer(
        &self,
        id: ApprovalId,
        approve: bool,
        reason: Option<String>,
    ) -> Result<(), ApprovalError> {
        let status = if approve {
            Status::Approved
        } else {
            Status::Refused {
                reason: reason.unwrap_or_else(|| "Pedro said no".to_owned()),
            }
        };
        self.settle(id, status).await
    }

    /// Move approval `id` from pending to `status`, only if it is still pending.
    async fn settle(&self, id: ApprovalId, status: Status) -> Result<(), ApprovalError> {
        let key = id.key()?;
        let (mut approval, version) = self
            .state
            .snapshot()
            .get::<Approval>(&key)?
            .ok_or_else(|| ApprovalError::NotFound(id.to_string()))?;
        match approval.status {
            Status::Pending => {}
            Status::Expired => return Err(ApprovalError::Expired(id)),
            Status::Approved | Status::Refused { .. } => {
                return Err(ApprovalError::AlreadyAnswered(id));
            }
        }
        approval.status = status;
        match self.state.put(&key, &approval, Expected::At(version)).await {
            Err(StateError::Conflict { .. }) => Err(ApprovalError::AlreadyAnswered(id)),
            other => other.map(drop).map_err(ApprovalError::from),
        }
    }
}
