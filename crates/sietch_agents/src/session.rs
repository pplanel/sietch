//! Sessions: an agent working toward an objective in a project, kept in the runtime state under
//! `sessions/` until whoever opened it confirms the end the agent proposed.

mod tools;

use std::{
    collections::HashSet,
    fmt,
    path::{Component, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use futures::{StreamExt as _, stream, stream::BoxStream};
use serde::{Deserialize, Serialize};
use sietch_common::{AgentId, Clock, NotASessionId, SessionId, Timestamp, error_chain};
use sietch_model::{Message, ToolResult};
use sietch_observability::Cost;
use sietch_state::{Expected, Key, KeyError, State, StateError};
pub use tools::FreeAgentSessionTools;
use tools::SessionTools;

use crate::{AgentError, Answer, AnswerEvent, FreeAgent, Query, Setting};

/// The prefix of every open session's key in the runtime state.
const PREFIX: &str = "sessions";

/// The prefix of each agent's total cost of sessions in the runtime state.
const COSTS: &str = "session_costs";

/// How many times a change to a session is retried when another write got there first.
const ATTEMPTS: usize = 16;

/// What a pruned tool result says in place of its content.
const PRUNED: &str = "[pruned after the turn: the answer already holds what it took from here]";

/// Where session `id` is kept in the runtime state.
fn key(id: SessionId) -> Result<Key, SessionError> {
    Ok(Key::parse(&format!("{PREFIX}/{id}"))?)
}

/// What a session exists to accomplish: non-blank text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Objective(String);

impl Objective {
    /// The objective `text`.
    ///
    /// # Errors
    /// [`SessionError::BlankObjective`] when `text` is empty or only whitespace.
    pub fn parse(text: impl Into<String>) -> Result<Self, SessionError> {
        let text = text.into();
        if text.trim().is_empty() {
            return Err(SessionError::BlankObjective);
        }
        Ok(Self(text))
    }

    /// The text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.0
    }
}

/// Who opened a session, and so who confirms its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Opener {
    /// Pedro, over the API.
    Pedro,
    /// The free agent of the session's own agent.
    FreeAgent,
}

impl fmt::Display for Opener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Pedro => "Pedro",
            Self::FreeAgent => "the agent's free agent",
        })
    }
}

/// Where a session stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum Stage {
    /// The agent works toward the objective.
    Working,
    /// The agent says the objective is accomplished; the session waits for whoever opened it.
    EndProposed {
        /// What the agent says was done.
        summary: String,
    },
}

/// An open session, as kept in the runtime state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// Its id.
    pub id: SessionId,
    /// The agent working in it.
    pub agent: AgentId,
    /// What it exists to accomplish.
    pub objective: Objective,
    /// The project it works in: only that project's rules join the guardrails' base.
    pub project: PathBuf,
    /// Who opened it.
    pub opened_by: Opener,
    /// When it was opened.
    pub opened_at: Timestamp,
    /// Where it stands.
    #[serde(flatten)]
    pub stage: Stage,
    /// What its model calls have cost.
    pub cost: Cost,
    /// The summarized reasoning of each of its model calls, oldest first.
    pub reasoning: Vec<String>,
    /// Its conversation so far, pruned after each turn.
    pub conversation: Vec<Message>,
}

/// One item of a session's turn, as it is written. An error is the last item.
pub type SessionTurn = BoxStream<'static, Result<AnswerEvent, SessionError>>;

/// Why a session could not do what was asked.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// No open session has this id.
    #[error("there is no open session {0}")]
    NotFound(String),
    /// The objective has no text.
    #[error("the objective is blank")]
    BlankObjective,
    /// The project is not a path a session can work in.
    #[error("{0} is not a project: it must be an absolute, normalized path below /")]
    NotAProject(PathBuf),
    /// A turn of the session is running; it takes one at a time.
    #[error("session {0} is in the middle of a turn")]
    Busy(SessionId),
    /// The end was asked for before the agent proposed it.
    #[error("the agent of session {0} has not proposed its end")]
    EndNotProposed(SessionId),
    /// Someone other than whoever opened the session tried to confirm its end.
    #[error("only {opener} can confirm the end of session {id}")]
    NotTheOpener {
        /// The session.
        id: SessionId,
        /// Who opened it.
        opener: Opener,
    },
    /// The agent's answer failed.
    #[error("the agent's answer failed")]
    Agent(#[source] AgentError),
    /// The runtime state failed.
    #[error("the runtime state failed")]
    State(#[from] StateError),
    /// A session's key could not be built.
    #[error("invalid session key")]
    Key(#[from] KeyError),
}

impl From<NotASessionId> for SessionError {
    fn from(error: NotASessionId) -> Self {
        Self::NotFound(error.0)
    }
}

/// The sessions of every agent, kept in the runtime state. Cheap to clone.
#[derive(Debug, Clone)]
pub struct Sessions {
    state: State,
    agent: FreeAgent,
    clock: Arc<dyn Clock>,
    /// The sessions with a turn running in this daemon.
    running: Arc<Mutex<HashSet<SessionId>>>,
}

impl Sessions {
    /// The sessions kept in `state`, their turns answered by `agent`, dated with `clock`.
    #[must_use]
    pub fn new(state: State, agent: FreeAgent, clock: Arc<dyn Clock>) -> Self {
        Self {
            state,
            agent,
            clock,
            running: Arc::default(),
        }
    }

    /// Open a session in which `agent` works toward `objective` in `project`, opened by
    /// `opener`; its id. No turn runs until one is asked for with [`Self::turn`].
    ///
    /// # Errors
    /// [`SessionError::NotAProject`] when `project` is not an absolute, normalized path below
    /// `/`; [`SessionError::State`] when the session cannot be kept.
    pub async fn open(
        &self,
        agent: AgentId,
        objective: Objective,
        project: PathBuf,
        opener: Opener,
    ) -> Result<SessionId, SessionError> {
        let normalized = !project
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir));
        if !project.is_absolute() || !normalized || project.parent().is_none() {
            return Err(SessionError::NotAProject(project));
        }
        let session = Session {
            id: SessionId::random(),
            agent,
            objective,
            project,
            opened_by: opener,
            opened_at: self.clock.now(),
            stage: Stage::Working,
            cost: Cost::default(),
            reasoning: Vec::new(),
            conversation: Vec::new(),
        };
        self.state
            .put(&key(session.id)?, &session, Expected::Absent)
            .await?;
        tracing::info!(id = %session.id, %agent, %opener, "opened a session");
        Ok(session.id)
    }

    /// Open session `id`.
    ///
    /// # Errors
    /// [`SessionError::NotFound`] when there is no such open session; [`SessionError::State`]
    /// when it cannot be read.
    pub fn get(&self, id: SessionId) -> Result<Session, SessionError> {
        self.read(id).map(|(session, _)| session)
    }

    /// The open sessions of every agent, oldest first.
    ///
    /// # Errors
    /// [`SessionError::State`] when a kept session cannot be read.
    pub fn list(&self) -> Result<Vec<Session>, SessionError> {
        let snapshot = self.state.snapshot();
        let prefix = Key::parse(PREFIX)?;
        let mut open = Vec::new();
        for key in snapshot.keys_under(&prefix) {
            if let Some((session, _)) = snapshot.get::<Session>(key)? {
                open.push(session);
            }
        }
        open.sort_by_key(|session| (session.opened_at, session.id));
        Ok(open)
    }

    /// What the sessions of `agent` have cost, open and closed.
    ///
    /// # Errors
    /// [`SessionError::State`] when the total cannot be read.
    pub fn agent_cost(&self, agent: AgentId) -> Result<Cost, SessionError> {
        Ok(self
            .state
            .snapshot()
            .get::<Cost>(&cost_key(agent)?)?
            .map_or_else(Cost::default, |(cost, _)| cost))
    }

    /// Run a turn of session `id`: its agent answers `text` after the session's conversation,
    /// with the objective in its prefix, the guardrails of its project, and the session's own
    /// tools (`propose_end`, `session_reasoning`). Each model call's cost and reasoning are kept
    /// as they arrive; when the answer ends, its conversation is kept with the tool results
    /// pruned. A turn on a session whose end was proposed puts it back to work.
    ///
    /// # Errors
    /// [`SessionError::Busy`] when a turn of the session is running; [`SessionError::NotFound`]
    /// when there is no such open session; [`SessionError::Agent`] when the answer cannot start.
    /// Later failures arrive in the turn, as its last item.
    pub async fn turn(&self, id: SessionId, text: Query) -> Result<SessionTurn, SessionError> {
        let running = Running::claim(&self.running, id)?;
        let session = self
            .change(id, |session| session.stage = Stage::Working)
            .await?;
        let setting = Setting {
            conversation: session.conversation.clone(),
            note: Some(note(&session)),
            project: Some(session.project.clone()),
            session: Some(id),
            tools: Some(Arc::new(SessionTools::new(self.clone(), id))),
        };
        let answer = self
            .agent
            .query_in(session.agent, text, setting)
            .await
            .map_err(SessionError::Agent)?;
        Ok(keep(self.clone(), id, session.agent, answer, running))
    }

    /// Start a turn of session `id` toward its objective, read to its end in the background:
    /// for a session nobody is there to drive, such as one the free agent opened. Its failures
    /// are logged, and recorded in history by the agent.
    pub fn start(&self, id: SessionId, objective: &Objective) {
        let sessions = self.clone();
        let prompt = Query::parse(objective.text());
        // Detached on purpose: the turn outlives whoever started it, and nothing waits for it.
        tokio::spawn(async move {
            let started = match prompt {
                Ok(prompt) => sessions.turn(id, prompt).await,
                Err(_) => Err(SessionError::BlankObjective),
            };
            let mut turn = match started {
                Ok(turn) => turn,
                Err(error) => {
                    tracing::error!(%id, error = %error_chain(&error), "could not start the session's turn");
                    return;
                }
            };
            while let Some(item) = turn.next().await {
                if let Err(error) = item {
                    tracing::error!(%id, error = %error_chain(&error), "the session's turn broke off");
                }
            }
        });
    }

    /// The agent's proposal that session `id` accomplished its objective, with what was done.
    ///
    /// # Errors
    /// [`SessionError::NotFound`] when there is no such open session; [`SessionError::State`]
    /// when the proposal cannot be kept.
    pub async fn propose_end(&self, id: SessionId, summary: String) -> Result<(), SessionError> {
        self.change(id, |session| {
            session.stage = Stage::EndProposed {
                summary: summary.clone(),
            };
        })
        .await
        .map(drop)
    }

    /// `by`'s confirmation of the end the agent of session `id` proposed: the session closes and
    /// leaves the runtime state; what it was when it closed.
    ///
    /// # Errors
    /// [`SessionError::NotTheOpener`] when `by` did not open it; [`SessionError::EndNotProposed`]
    /// when its agent has not proposed the end; [`SessionError::Busy`] while a turn of it runs;
    /// [`SessionError::NotFound`] when there is no such open session; [`SessionError::State`]
    /// when the end cannot be kept.
    pub async fn confirm_end(&self, id: SessionId, by: Opener) -> Result<Session, SessionError> {
        let _running = Running::claim(&self.running, id)?;
        let (session, version) = self.read(id)?;
        if session.opened_by != by {
            return Err(SessionError::NotTheOpener {
                id,
                opener: session.opened_by,
            });
        }
        if session.stage == Stage::Working {
            return Err(SessionError::EndNotProposed(id));
        }
        match self.state.delete(&key(id)?, Expected::At(version)).await {
            // It changed since it was read: its agent went back to work.
            Err(StateError::Conflict { .. }) => Err(SessionError::EndNotProposed(id)),
            Err(error) => Err(error.into()),
            Ok(_) => {
                tracing::info!(%id, agent = %session.agent, opener = %by, "closed a session");
                Ok(session)
            }
        }
    }

    fn read(&self, id: SessionId) -> Result<(Session, sietch_state::Version), SessionError> {
        self.state
            .snapshot()
            .get::<Session>(&key(id)?)?
            .ok_or_else(|| SessionError::NotFound(id.to_string()))
    }

    /// Apply `change` to session `id` and keep it, read again when another write got there
    /// first; the session as kept.
    async fn change(
        &self,
        id: SessionId,
        mut change: impl FnMut(&mut Session) + Send,
    ) -> Result<Session, SessionError> {
        let key = key(id)?;
        let mut attempts = 0;
        loop {
            let (mut session, version) = self.read(id)?;
            change(&mut session);
            attempts += 1;
            match self.state.put(&key, &session, Expected::At(version)).await {
                Ok(_) => return Ok(session),
                Err(StateError::Conflict { .. }) if attempts < ATTEMPTS => {}
                Err(error) => return Err(error.into()),
            }
        }
    }

    /// Add `cost` to what `agent`'s sessions have cost.
    async fn add_agent_cost(&self, agent: AgentId, cost: Cost) -> Result<(), SessionError> {
        let key = cost_key(agent)?;
        let mut attempts = 0;
        loop {
            let current = self.state.snapshot().get::<Cost>(&key)?;
            let (total, expected) = match current {
                Some((total, version)) => (total, Expected::At(version)),
                None => (Cost::default(), Expected::Absent),
            };
            attempts += 1;
            match self.state.put(&key, &total.plus(cost), expected).await {
                Ok(_) => return Ok(()),
                Err(StateError::Conflict { .. }) if attempts < ATTEMPTS => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
}

fn cost_key(agent: AgentId) -> Result<Key, SessionError> {
    Ok(Key::parse(&format!("{COSTS}/{agent}"))?)
}

/// What the session adds to its agent's prefix.
fn note(session: &Session) -> String {
    format!(
        "You are in a session opened by {opener}, working in the project {project}.\n\
         Its objective: {objective}\n\
         When the objective is accomplished, call `propose_end` with a summary of what was done; \
         the session ends when {opener} confirms. Call `session_reasoning` to reread your \
         summarized reasoning in this session.",
        opener = session.opened_by,
        project = session.project.display(),
        objective = session.objective.text(),
    )
}

/// `conversation` with the content of every tool result replaced: once a turn is answered, the
/// answer holds what it took from them, and the calls stay paired with their results.
fn prune(conversation: Vec<Message>) -> Vec<Message> {
    conversation
        .into_iter()
        .map(|message| match message {
            Message::ToolResults(results) => Message::ToolResults(
                results
                    .into_iter()
                    .map(|result| ToolResult {
                        content: PRUNED.to_owned(),
                        ..result
                    })
                    .collect(),
            ),
            other => other,
        })
        .collect()
}

/// `answer` as a turn of session `id`: each call's cost and reasoning, then the conversation,
/// kept in the session as they arrive. A failure to keep them is logged and does not cut the
/// answer short, which still runs to its end and is recorded; it comes as the last item. The
/// session takes another turn once this one is dropped.
fn keep(
    sessions: Sessions,
    id: SessionId,
    agent: AgentId,
    answer: Answer,
    running: Running,
) -> SessionTurn {
    let turning = Turning {
        sessions,
        answer,
        _running: running,
        unkept: None,
    };
    stream::unfold(Some(turning), move |state| async move {
        let mut turning = state?;
        let Some(item) = turning.answer.next().await else {
            return turning.unkept.take().map(|error| (Err(error), None));
        };
        let kept = match &item {
            Ok(AnswerEvent::Call { cost, reasoning }) => {
                keep_call(&turning.sessions, id, agent, *cost, reasoning).await
            }
            Ok(AnswerEvent::Conversation(conversation)) => {
                let pruned = prune(conversation.clone());
                turning
                    .sessions
                    .change(id, |session| session.conversation.clone_from(&pruned))
                    .await
                    .map(drop)
            }
            Ok(_) | Err(_) => Ok(()),
        };
        if let Err(error) = kept {
            tracing::error!(%id, error = %error_chain(&error), "could not keep the session's turn");
            turning.unkept.get_or_insert(error);
        }
        match item {
            Ok(event) => Some((Ok(event), Some(turning))),
            Err(error) => Some((Err(SessionError::Agent(error)), None)),
        }
    })
    .boxed()
}

/// A turn of a session, streaming.
struct Turning {
    sessions: Sessions,
    answer: Answer,
    /// Held until the turn is dropped, which releases the session.
    _running: Running,
    /// The first failure to keep what the turn did.
    unkept: Option<SessionError>,
}

/// Keep one model call of session `id`: its cost and reasoning, and its cost in `agent`'s total.
async fn keep_call(
    sessions: &Sessions,
    id: SessionId,
    agent: AgentId,
    cost: Cost,
    reasoning: &str,
) -> Result<(), SessionError> {
    sessions
        .change(id, |session| {
            session.cost = session.cost.plus(cost);
            session.reasoning.push(reasoning.to_owned());
        })
        .await?;
    sessions.add_agent_cost(agent, cost).await
}

/// A session's claim to run: one at a time per session, released when dropped.
#[derive(Debug)]
struct Running {
    id: SessionId,
    running: Arc<Mutex<HashSet<SessionId>>>,
}

impl Running {
    fn claim(
        running: &Arc<Mutex<HashSet<SessionId>>>,
        id: SessionId,
    ) -> Result<Self, SessionError> {
        // The set only holds ids, and no code panics while holding it, so a poisoned lock still
        // holds a consistent set.
        let claimed = running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id);
        if !claimed {
            return Err(SessionError::Busy(id));
        }
        Ok(Self {
            id,
            running: Arc::clone(running),
        })
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.id);
    }
}

#[cfg(test)]
mod tests {
    use sietch_model::AssistantTurn;

    use super::*;

    #[test]
    fn pruning_keeps_each_call_paired_with_its_result_but_drops_the_content() {
        let result = ToolResult {
            call_id: "toolu_1".into(),
            name: "read".into(),
            content: "a long file".into(),
            is_error: false,
        };
        let conversation = vec![
            Message::User("look".into()),
            Message::Assistant(AssistantTurn::default()),
            Message::ToolResults(vec![result.clone()]),
        ];

        let pruned = prune(conversation);

        assert_eq!(pruned[0], Message::User("look".into()));
        assert_eq!(
            pruned[2],
            Message::ToolResults(vec![ToolResult {
                content: PRUNED.into(),
                ..result
            }])
        );
    }
}
