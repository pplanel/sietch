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
}

/// Something only Pedro can decide.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    /// Its id.
    pub id: ApprovalId,
    /// The agent that asks.
    pub agent: AgentId,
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
    /// Pedro did not answer in time; the approval stays in the queue.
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
    /// The approval enters the queue and Pedro is alerted; an alert that fails is logged and the
    /// approval waits all the same.
    ///
    /// # Errors
    /// [`ApprovalError::State`] when the approval cannot be kept.
    pub async fn ask(
        &self,
        agent: AgentId,
        what: String,
        why: String,
    ) -> Result<Answer, ApprovalError> {
        let approval = Approval {
            id: ApprovalId(Uuid::new_v4()),
            agent,
            what,
            why,
            asked_at: self.clock.now(),
            status: Status::Pending,
        };
        let key = approval.id.key()?;
        self.state.put(&key, &approval, Expected::Absent).await?;
        if let Err(error) = self.notifier.notify(&approval).await {
            tracing::warn!(id = %approval.id, error = %error_chain(&error), "the approval waits, but Pedro was not alerted");
        }
        let mut watching = self.state.clone();
        let wait = async {
            loop {
                match watching.snapshot().get::<Approval>(&key)? {
                    Some((
                        Approval {
                            status: Status::Approved,
                            ..
                        },
                        _,
                    )) => return Ok(Answer::Approved),
                    Some((
                        Approval {
                            status: Status::Refused { reason },
                            ..
                        },
                        _,
                    )) => {
                        return Ok(Answer::Refused(reason));
                    }
                    Some(_) => {}
                    None => return Err(ApprovalError::NotFound(approval.id.to_string())),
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
    /// [`ApprovalError::State`] when the answer cannot be kept.
    pub async fn answer(
        &self,
        id: ApprovalId,
        approve: bool,
        reason: Option<String>,
    ) -> Result<(), ApprovalError> {
        let key = id.key()?;
        let (mut approval, version) = self
            .state
            .snapshot()
            .get::<Approval>(&key)?
            .ok_or_else(|| ApprovalError::NotFound(id.to_string()))?;
        if approval.status != Status::Pending {
            return Err(ApprovalError::AlreadyAnswered(id));
        }
        approval.status = if approve {
            Status::Approved
        } else {
            Status::Refused {
                reason: reason.unwrap_or_else(|| "Pedro said no".to_owned()),
            }
        };
        match self.state.put(&key, &approval, Expected::At(version)).await {
            Err(StateError::Conflict { .. }) => Err(ApprovalError::AlreadyAnswered(id)),
            other => other.map(drop).map_err(ApprovalError::from),
        }
    }
}
