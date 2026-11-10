mod demo;
mod history;

use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Component, Path},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use futures::{FutureExt, StreamExt, channel::oneshot, future::BoxFuture, stream};
use sietch_common::{AgentId, Clock, SessionId, Timestamp};
use sietch_guardrails::Action;
use sietch_observability::Cost;

use super::{
    AgentRule, Answer, Answered, Approval, ApprovalId, ApprovalKind, ApprovalStatus, ApprovalView,
    Client, ClientError, Effect, EndedSession, GuardrailsView, Health, OpenSession, Opener, Replay,
    Rule, ServiceHealth, SessionView, Stage, Status, TurnEvent, TurnStream,
};

/// What a refused approval says when Pedro gave no reason, as the daemon words it.
const DEFAULT_REFUSAL: &str = "Pedro said no";

/// The services the daemon registers, in order.
const SERVICES: [&str; 7] = [
    "health",
    "guardrails",
    "chat",
    "sessions",
    "approvals",
    "dashboard",
    "http",
];

/// The first id the mock gives an approval it queues itself; the demo's own use the numbers below.
const FIRST_QUEUED_APPROVAL: u64 = 1_000;

/// One step of a scripted turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Send this event.
    Emit(TurnEvent),
    /// A tool call that waits for Pedro.
    Ask(Ask),
}

/// A tool call that waits for Pedro: the mock queues an approval, sends `approval_requested`,
/// and goes quiet until the approval is answered, as the daemon does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    /// The `id` of the model's tool call that waits.
    pub call: String,
    /// The action, as the queue shows it.
    pub what: String,
    /// The action as the guardrails see it; a persistent approval turns it into a rule, so without
    /// it the approval cannot be persistent.
    pub action: Option<Action>,
    /// Why the agent wants it.
    pub why: String,
    /// What the turn sends when it is approved.
    pub approved: Vec<TurnEvent>,
    /// What the turn sends when it is refused.
    pub refused: Vec<TurnEvent>,
}

/// The context window the mock's model has, in tokens (`proposed` on the session view).
pub const CONTEXT_WINDOW: u64 = 1_000_000;

/// The turn a session plays when none was queued for it, given the moment it starts.
type Script = fn(&SessionView, Timestamp) -> Vec<Step>;

/// A daemon in memory, with scripted turns, for building and testing the GUI without one.
///
/// It behaves as the daemon documents itself: a second turn on a running session conflicts, a
/// turn waits on an approval until it is answered, an answered approval cannot be answered
/// again, an unserved agent is not found. Time comes from the injected clock.
#[derive(Debug, Clone)]
pub struct MockClient {
    clock: Arc<dyn Clock>,
    state: Arc<Mutex<State>>,
}

#[derive(Debug)]
struct State {
    health: Health,
    served: Vec<AgentId>,
    sessions: Vec<SessionView>,
    approvals: Vec<ApprovalView>,
    /// The action behind each approval the mock queued, which the daemon keeps with it.
    actions: HashMap<ApprovalId, Action>,
    next_approval: u64,
    guardrails: GuardrailsView,
    asking: HashMap<ApprovalId, oneshot::Sender<Answer>>,
    running: HashSet<SessionId>,
    /// What each session already holds, which `replay` serves.
    histories: HashMap<SessionId, Vec<Replay>>,
    turns: VecDeque<Vec<Step>>,
    fallback: Script,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    // The state holds plain data and no invariant spans a panic, so a poisoned lock is still good.
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An approval id made from a number, so the mock's ids do not change from one run to the next.
/// The daemon's `ApprovalId` can be made only by parsing (proposed: a constructor).
#[allow(clippy::expect_used)] // The text is a well-formed UUID by construction.
fn approval_id(n: u64) -> ApprovalId {
    ApprovalId::parse(&format!("00000000-0000-4000-8000-{n:012}")).expect("a well-formed UUID")
}

/// A cost of `pico` pico-dollars. The observability `Cost` has no constructor (proposed: one);
/// it is a transparent `u64`, so any `u64` reads back as one.
#[allow(clippy::expect_used)] // A `u64` is always a `Cost`.
fn cost(pico: u64) -> Cost {
    serde_json::from_value(serde_json::Value::from(pico)).expect("a u64 is a Cost")
}

impl MockClient {
    /// A daemon that is up, serves every agent, and has nothing in it. A turn nobody scripted
    /// answers "ok".
    #[must_use]
    pub fn empty(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            state: Arc::new(Mutex::new(State {
                health: Health::of(all_up()),
                served: AgentId::ALL.to_vec(),
                sessions: Vec::new(),
                approvals: Vec::new(),
                actions: HashMap::new(),
                next_approval: FIRST_QUEUED_APPROVAL,
                guardrails: GuardrailsView::default(),
                asking: HashMap::new(),
                running: HashSet::new(),
                histories: HashMap::new(),
                turns: VecDeque::new(),
                fallback: trivial_turn,
            })),
        }
    }

    /// A daemon with something to look at: a degraded service, sessions in each stage (one
    /// opened by the free agent), approvals in each status, rules (one from a persistent
    /// approval), and a turn that explores a repository and asks to run its tests. It serves
    /// Liet and Duncan, not Thufir.
    #[must_use]
    pub fn demo(clock: Arc<dyn Clock>) -> Self {
        let now = clock.now();
        let mut client = Self::empty(clock)
            .serving(&[AgentId::Liet, AgentId::Duncan])
            .with_health(demo::health())
            .with_guardrails(demo::guardrails());
        for session in demo::sessions(now) {
            client = client.with_session(session);
        }
        for approval in demo::approvals(now) {
            client = client.with_approval(approval);
        }
        let sessions = lock(&client.state).sessions.clone();
        for (session, history) in history::demo(&sessions) {
            client = client.with_history(session, history);
        }
        lock(&client.state).fallback = demo::turn;
        client
    }

    /// This daemon serving only `agents`.
    #[must_use]
    pub fn serving(self, agents: &[AgentId]) -> Self {
        lock(&self.state).served = agents.to_vec();
        self
    }

    /// This daemon with `health` as its health.
    #[must_use]
    pub fn with_health(self, health: Health) -> Self {
        lock(&self.state).health = health;
        self
    }

    /// This daemon with `session` already open.
    #[must_use]
    pub fn with_session(self, session: SessionView) -> Self {
        lock(&self.state).sessions.push(session);
        self
    }

    /// This daemon with `history` as what `session` already holds, which `replay` serves.
    #[must_use]
    pub fn with_history(self, session: SessionId, history: Vec<Replay>) -> Self {
        lock(&self.state).histories.insert(session, history);
        self
    }

    /// This daemon with `guardrails` as the rules in force.
    #[must_use]
    pub fn with_guardrails(self, guardrails: GuardrailsView) -> Self {
        lock(&self.state).guardrails = guardrails;
        self
    }

    /// This daemon with `approval` already in the queue. Nothing waits on it, and it has no action
    /// behind it, so it cannot be answered as persistent.
    #[must_use]
    pub fn with_approval(self, approval: ApprovalView) -> Self {
        lock(&self.state).approvals.push(approval);
        self
    }

    /// This daemon playing `steps` in the next turn nobody has scripted yet; turns take their
    /// scripts in the order they were added.
    #[must_use]
    pub fn with_turn(self, steps: Vec<Step>) -> Self {
        lock(&self.state).turns.push_back(steps);
        self
    }

    fn open(&self, request: OpenSession) -> Result<SessionId, ClientError> {
        if request.objective.trim().is_empty() {
            return Err(ClientError::Invalid {
                reason: "the objective is blank".to_owned(),
            });
        }
        if !is_normalized_absolute(&request.project) {
            return Err(ClientError::Invalid {
                reason: "the project must be an absolute, normalized path".to_owned(),
            });
        }
        let mut state = lock(&self.state);
        if !state.served.contains(&request.agent) {
            return Err(not_served(request.agent));
        }
        let id = SessionId::random();
        state.sessions.push(SessionView {
            id,
            agent: request.agent,
            objective: request.objective,
            project: request.project,
            opened_by: Opener::Pedro,
            opened_at: self.clock.now(),
            stage: Stage::Working,
            cost: Cost::default().to_string(),
            context_window: Some(CONTEXT_WINDOW),
        });
        drop(state);
        Ok(id)
    }

    fn start_turn(&self, session: SessionId, text: &str) -> Result<Run, ClientError> {
        if text.trim().is_empty() {
            return Err(ClientError::Invalid {
                reason: "the text is blank".to_owned(),
            });
        }
        let now = self.clock.now();
        let mut state = lock(&self.state);
        let view = state
            .sessions
            .iter()
            .find(|view| view.id == session)
            .ok_or_else(|| no_session(session))?
            .clone();
        if state.running.contains(&session) {
            return Err(ClientError::Conflict {
                reason: "a turn of this session is already running".to_owned(),
            });
        }
        // A turn on a session whose end was proposed takes it back to work.
        if let Some(stored) = state
            .sessions
            .iter_mut()
            .find(|stored| stored.id == session)
        {
            stored.stage = Stage::Working;
        }
        state.running.insert(session);
        let steps = state
            .turns
            .pop_front()
            .unwrap_or_else(|| (state.fallback)(&view, now));
        drop(state);
        Ok(Run {
            state: Arc::clone(&self.state),
            clock: Arc::clone(&self.clock),
            session,
            agent: view.agent,
            steps: steps.into(),
            queued: VecDeque::new(),
            waiting: None,
        })
    }

    fn end(&self, session: SessionId) -> Result<EndedSession, ClientError> {
        let mut state = lock(&self.state);
        let view = state
            .sessions
            .iter()
            .find(|view| view.id == session)
            .ok_or_else(|| no_session(session))?;
        if state.running.contains(&session) {
            return Err(ClientError::Conflict {
                reason: "a turn of this session is running".to_owned(),
            });
        }
        if !matches!(view.stage, Stage::EndProposed { .. }) {
            return Err(ClientError::Conflict {
                reason: "no end was proposed for this session".to_owned(),
            });
        }
        if view.opened_by == Opener::FreeAgent {
            return Err(ClientError::Forbidden {
                reason: "only the one who opened the session confirms its end".to_owned(),
            });
        }
        let ended = EndedSession {
            closed: session,
            cost: view.cost.clone(),
        };
        state.sessions.retain(|view| view.id != session);
        drop(state);
        Ok(ended)
    }

    fn answer_now(&self, approval: ApprovalId, answer: Answer) -> Result<Answered, ClientError> {
        let mut state = lock(&self.state);
        let entry = state
            .approvals
            .iter()
            .find(|entry| entry.approval.id == approval)
            .ok_or_else(|| ClientError::NotFound {
                what: format!("approval {approval}"),
            })?;
        match entry.approval.status {
            ApprovalStatus::Pending => {}
            ApprovalStatus::Expired => {
                return Err(ClientError::Gone {
                    what: format!("approval {approval} expired"),
                });
            }
            ApprovalStatus::Approved | ApprovalStatus::Refused { .. } => {
                return Err(ClientError::Conflict {
                    reason: format!("approval {approval} was already answered"),
                });
            }
        }
        // Everything that can refuse the answer is checked before anything changes.
        let agent_rule = answer
            .persistent
            .then(|| persistent_rule(entry, state.actions.get(&approval), &answer))
            .transpose()?;
        let status = if answer.approve {
            ApprovalStatus::Approved
        } else {
            ApprovalStatus::Refused {
                reason: answer
                    .reason
                    .clone()
                    .unwrap_or_else(|| DEFAULT_REFUSAL.to_owned()),
            }
        };
        if let Some(entry) = state
            .approvals
            .iter_mut()
            .find(|entry| entry.approval.id == approval)
        {
            entry.approval.status = status;
        }
        let rule = agent_rule.map(|agent_rule| {
            let rule = agent_rule.rule.clone();
            state.guardrails.agents.push(agent_rule);
            rule
        });
        if let Some(waiting) = state.asking.remove(&approval)
            && waiting.send(answer).is_err()
        {
            tracing::warn!(%approval, "the turn that waited on this approval is gone");
        }
        drop(state);
        Ok(Answered {
            answered: approval,
            rule,
        })
    }
}

/// The rule a persistent answer adds: an `allow` for the action approved or a `deny` for the one
/// refused (carrying the comment), tied to the agent that asked. For a command the rule matches the
/// text it starts with, as the daemon's rules do, and `under` confines the directory it runs in.
fn persistent_rule(
    entry: &ApprovalView,
    action: Option<&Action>,
    answer: &Answer,
) -> Result<AgentRule, ClientError> {
    let invalid = |reason: &str| ClientError::Invalid {
        reason: reason.to_owned(),
    };
    let approval = &entry.approval;
    if approval.kind != ApprovalKind::Action {
        return Err(invalid("only the approval of an action can be persistent"));
    }
    let agent = approval
        .agent
        .ok_or_else(|| invalid("the approval names no agent to tie a rule to"))?;
    let action =
        action.ok_or_else(|| invalid("the approval carries no action to turn into a rule"))?;
    let (under, command) = match action {
        Action::Run { command, cwd } => (cwd.clone(), Some(command.clone())),
        Action::Read { path }
        | Action::Write { path }
        | Action::List { path }
        | Action::Search { path, .. } => (path.clone(), None),
    };
    Ok(AgentRule {
        agent,
        rule: Rule {
            effect: if answer.approve {
                Effect::Allow
            } else {
                Effect::Deny
            },
            actions: vec![action.kind()],
            under: Some(under),
            command,
            reason: Some(match (answer.approve, &answer.reason) {
                (true, _) => format!("approved as persistent: {}", approval.what),
                (false, Some(comment)) => format!("refused as persistent: {comment}"),
                (false, None) => format!("refused as persistent: {}", approval.what),
            }),
        },
        approval: approval.id,
    })
}

impl Client for MockClient {
    fn health(&self) -> BoxFuture<'_, Result<Health, ClientError>> {
        let health = lock(&self.state).health.clone();
        futures::future::ready(Ok(health)).boxed()
    }

    fn sessions(&self) -> BoxFuture<'_, Result<Vec<SessionView>, ClientError>> {
        let sessions = lock(&self.state).sessions.clone();
        futures::future::ready(Ok(sessions)).boxed()
    }

    fn open_session(&self, request: OpenSession) -> BoxFuture<'_, Result<SessionId, ClientError>> {
        futures::future::ready(self.open(request)).boxed()
    }

    fn turn(&self, session: SessionId, text: String) -> TurnStream {
        match self.start_turn(session, &text) {
            Ok(run) => run.into_stream(),
            Err(error) => stream::once(futures::future::ready(Err(error))).boxed(),
        }
    }

    fn replay(&self, session: SessionId) -> BoxFuture<'_, Result<Vec<Replay>, ClientError>> {
        let state = lock(&self.state);
        let found = if state.sessions.iter().any(|view| view.id == session) {
            Ok(state.histories.get(&session).cloned().unwrap_or_default())
        } else {
            Err(no_session(session))
        };
        drop(state);
        futures::future::ready(found).boxed()
    }

    fn end_session(&self, session: SessionId) -> BoxFuture<'_, Result<EndedSession, ClientError>> {
        futures::future::ready(self.end(session)).boxed()
    }

    fn approvals(&self) -> BoxFuture<'_, Result<Vec<ApprovalView>, ClientError>> {
        let approvals = lock(&self.state).approvals.clone();
        futures::future::ready(Ok(approvals)).boxed()
    }

    fn answer(
        &self,
        approval: ApprovalId,
        answer: Answer,
    ) -> BoxFuture<'_, Result<Answered, ClientError>> {
        futures::future::ready(self.answer_now(approval, answer)).boxed()
    }

    fn guardrails(&self) -> BoxFuture<'_, Result<GuardrailsView, ClientError>> {
        let guardrails = lock(&self.state).guardrails.clone();
        futures::future::ready(Ok(guardrails)).boxed()
    }
}

fn all_up() -> Vec<ServiceHealth> {
    SERVICES
        .iter()
        .map(|name| ServiceHealth {
            name: (*name).to_owned(),
            status: Status::Up,
            reason: None,
        })
        .collect()
}

fn is_normalized_absolute(path: &Path) -> bool {
    path.is_absolute()
        && path.components().all(|part| {
            matches!(
                part,
                Component::RootDir | Component::Prefix(_) | Component::Normal(_)
            )
        })
}

fn not_served(agent: AgentId) -> ClientError {
    ClientError::NotFound {
        what: format!("this daemon does not serve {agent}"),
    }
}

fn no_session(session: SessionId) -> ClientError {
    ClientError::NotFound {
        what: format!("session {session}"),
    }
}

/// A turn in progress: it hands out its script one event at a time, and stops at an approval
/// until it is answered.
struct Run {
    state: Arc<Mutex<State>>,
    clock: Arc<dyn Clock>,
    session: SessionId,
    agent: AgentId,
    steps: VecDeque<Step>,
    queued: VecDeque<TurnEvent>,
    waiting: Option<Waiting>,
}

struct Waiting {
    answer: oneshot::Receiver<Answer>,
    approved: Vec<TurnEvent>,
    refused: Vec<TurnEvent>,
}

impl Drop for Run {
    fn drop(&mut self) {
        // Whether the turn finished or the stream was dropped, the session is free again.
        lock(&self.state).running.remove(&self.session);
    }
}

impl Run {
    fn into_stream(self) -> TurnStream {
        stream::unfold(self, |mut run| async move {
            run.next_event().await.map(|item| (item, run))
        })
        .boxed()
    }

    async fn next_event(&mut self) -> Option<Result<TurnEvent, ClientError>> {
        loop {
            if let Some(event) = self.queued.pop_front() {
                return Some(Ok(event));
            }
            if let Some(waiting) = self.waiting.take() {
                let Ok(answer) = waiting.answer.await else {
                    self.steps.clear();
                    return Some(Err(ClientError::Unavailable {
                        reason: "the approval was withdrawn".to_owned(),
                    }));
                };
                self.queued.extend(if answer.approve {
                    waiting.approved
                } else {
                    waiting.refused
                });
                continue;
            }
            return match self.steps.pop_front()? {
                Step::Emit(event) => Some(Ok(event)),
                Step::Ask(ask) => Some(Ok(self.ask(ask))),
            };
        }
    }

    fn ask(&mut self, ask: Ask) -> TurnEvent {
        let (sender, receiver) = oneshot::channel();
        let approval = {
            let mut state = lock(&self.state);
            let approval = approval_id(state.next_approval);
            state.next_approval += 1;
            state.approvals.push(ApprovalView {
                approval: Approval {
                    id: approval,
                    kind: ApprovalKind::Action,
                    agent: Some(self.agent),
                    what: ask.what,
                    why: ask.why,
                    asked_at: self.clock.now(),
                    status: ApprovalStatus::Pending,
                },
                session: Some(self.session),
                call: Some(ask.call.clone()),
            });
            if let Some(action) = ask.action {
                state.actions.insert(approval, action);
            }
            state.asking.insert(approval, sender);
            approval
        };
        self.waiting = Some(Waiting {
            answer: receiver,
            approved: ask.approved,
            refused: ask.refused,
        });
        TurnEvent::ApprovalRequested {
            approval,
            call: ask.call,
        }
    }
}

fn trivial_turn(_: &SessionView, _: Timestamp) -> Vec<Step> {
    vec![
        Step::Emit(TurnEvent::Text {
            text: "ok".to_owned(),
        }),
        Step::Emit(TurnEvent::Done),
    ]
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use futures::executor::block_on;
    use sietch_common::FixedClock;

    use super::*;
    use crate::client::{ActionKind, Outcome};

    const NOW: u64 = 1_794_000_000_000;

    fn clock() -> Arc<dyn Clock> {
        Arc::new(FixedClock::at(Timestamp::from_unix_millis(NOW)))
    }

    fn open(client: &MockClient, agent: AgentId) -> SessionId {
        block_on(client.open_session(OpenSession {
            agent,
            objective: "learn".to_owned(),
            project: PathBuf::from("/work/project"),
        }))
        .expect("the session opens")
    }

    fn events(client: &MockClient, session: SessionId) -> Vec<Result<TurnEvent, ClientError>> {
        block_on(client.turn(session, "go".to_owned()).collect())
    }

    fn say(text: &str) -> TurnEvent {
        TurnEvent::Text {
            text: text.to_owned(),
        }
    }

    fn ask() -> Ask {
        Ask {
            call: "toolu_1".to_owned(),
            what: "shell `cargo test`".to_owned(),
            action: Some(Action::Run {
                command: "cargo test".to_owned(),
                cwd: PathBuf::from("/work/project"),
            }),
            why: "see it pass".to_owned(),
            approved: vec![say("approved"), TurnEvent::Done],
            refused: vec![say("refused"), TurnEvent::Done],
        }
    }

    /// Drive a turn up to its approval request; the turn is then waiting on the queue.
    fn until_asked(stream: &mut TurnStream) -> (Vec<TurnEvent>, ApprovalId) {
        let mut seen = Vec::new();
        loop {
            let event = block_on(stream.next())
                .expect("the turn reaches its approval")
                .expect("no error before it");
            if let TurnEvent::ApprovalRequested { approval, .. } = event {
                seen.push(event);
                return (seen, approval);
            }
            seen.push(event);
        }
    }

    fn status_of(client: &MockClient, approval: ApprovalId) -> ApprovalStatus {
        block_on(client.approvals())
            .expect("approvals")
            .into_iter()
            .find(|entry| entry.approval.id == approval)
            .expect("it is in the queue")
            .approval
            .status
    }

    #[test]
    fn the_demo_daemon_has_something_to_show() {
        let client = MockClient::demo(clock());
        let health = block_on(client.health()).expect("health");
        assert_eq!(health.status, Status::Degraded);

        let sessions = block_on(client.sessions()).expect("sessions");
        assert_eq!(sessions.len(), 3);
        assert!(
            sessions
                .iter()
                .any(|s| matches!(s.stage, Stage::EndProposed { .. }))
        );
        assert!(sessions.iter().any(|s| s.opened_by == Opener::FreeAgent));

        let approvals = block_on(client.approvals()).expect("approvals");
        let statuses: Vec<_> = approvals.iter().map(|a| &a.approval.status).collect();
        for status in [
            ApprovalStatus::Pending,
            ApprovalStatus::Approved,
            ApprovalStatus::Expired,
        ] {
            assert!(statuses.contains(&&status), "{status:?}");
        }
    }

    #[test]
    fn the_demo_guardrails_hold_a_rule_tied_to_the_agent_that_was_approved() {
        let client = MockClient::demo(clock());
        let guardrails = block_on(client.guardrails()).expect("guardrails");
        let approvals = block_on(client.approvals()).expect("approvals");

        assert_eq!(guardrails.agents.len(), 1);
        let tied = &guardrails.agents[0];
        assert_eq!(tied.agent, AgentId::Duncan);
        let approval = approvals
            .iter()
            .find(|entry| entry.approval.id == tied.approval)
            .expect("the rule names an approval in the queue");
        assert_eq!(approval.approval.agent, Some(tied.agent));
        assert_eq!(approval.approval.status, ApprovalStatus::Approved);
    }

    #[test]
    fn a_session_opens_with_the_clocks_time_and_no_cost() {
        let client = MockClient::empty(clock());
        let id = open(&client, AgentId::Duncan);

        let sessions = block_on(client.sessions()).expect("sessions");
        let session = sessions.iter().find(|s| s.id == id).expect("it is listed");
        assert_eq!(session.opened_at, Timestamp::from_unix_millis(NOW));
        assert_eq!(session.cost, "$0.000000000000");
        assert_eq!(session.stage, Stage::Working);
        assert_eq!(session.opened_by, Opener::Pedro);
    }

    #[test]
    fn a_session_needs_an_objective_and_an_absolute_normalized_project() {
        let client = MockClient::empty(clock());
        let open = |objective: &str, project: &str| {
            block_on(client.open_session(OpenSession {
                agent: AgentId::Liet,
                objective: objective.to_owned(),
                project: PathBuf::from(project),
            }))
        };
        assert!(matches!(
            open("  ", "/work"),
            Err(ClientError::Invalid { .. })
        ));
        assert!(matches!(
            open("learn", "work"),
            Err(ClientError::Invalid { .. })
        ));
        assert!(matches!(
            open("learn", "/work/../etc"),
            Err(ClientError::Invalid { .. })
        ));
        assert!(open("learn", "/work").is_ok());
    }

    #[test]
    fn an_agent_the_daemon_does_not_serve_is_not_found() {
        let client = MockClient::demo(clock());
        let result = block_on(client.open_session(OpenSession {
            agent: AgentId::Thufir,
            objective: "learn".to_owned(),
            project: PathBuf::from("/work"),
        }));
        assert!(matches!(result, Err(ClientError::NotFound { .. })));
    }

    #[test]
    fn a_turn_streams_its_script_in_order_and_ends() {
        let client = MockClient::empty(clock()).with_turn(vec![
            Step::Emit(say("one")),
            Step::Emit(say("two")),
            Step::Emit(TurnEvent::Done),
        ]);
        let session = open(&client, AgentId::Liet);

        let played: Vec<_> = events(&client, session)
            .into_iter()
            .collect::<Result<_, _>>()
            .expect("no error");
        assert_eq!(played, vec![say("one"), say("two"), TurnEvent::Done]);
    }

    #[test]
    fn an_unscripted_turn_answers_ok() {
        let client = MockClient::empty(clock());
        let session = open(&client, AgentId::Liet);
        let played: Vec<_> = events(&client, session)
            .into_iter()
            .collect::<Result<_, _>>()
            .expect("no error");
        assert_eq!(played, vec![say("ok"), TurnEvent::Done]);
    }

    #[test]
    fn a_turn_needs_a_known_session_and_some_text() {
        let client = MockClient::empty(clock());
        let unknown = events(&client, SessionId::random());
        assert!(matches!(
            unknown.as_slice(),
            [Err(ClientError::NotFound { .. })]
        ));

        let session = open(&client, AgentId::Liet);
        let blank: Vec<_> = block_on(client.turn(session, "  ".to_owned()).collect());
        assert!(matches!(
            blank.as_slice(),
            [Err(ClientError::Invalid { .. })]
        ));
    }

    #[test]
    fn a_session_runs_one_turn_at_a_time_and_is_freed_when_it_ends() {
        let client = MockClient::empty(clock());
        let session = open(&client, AgentId::Liet);

        let first = client.turn(session, "one".to_owned());
        let second = block_on(client.turn(session, "two".to_owned()).collect::<Vec<_>>());
        assert!(matches!(
            second.as_slice(),
            [Err(ClientError::Conflict { .. })]
        ));

        drop(first);
        assert!(events(&client, session).iter().all(Result::is_ok));
    }

    #[test]
    fn a_turn_waits_on_an_approval_and_goes_on_when_it_is_approved() {
        let client = MockClient::empty(clock()).with_turn(vec![Step::Ask(ask())]);
        let session = open(&client, AgentId::Liet);
        let mut stream = client.turn(session, "go".to_owned());
        let (_, approval) = until_asked(&mut stream);

        let queue = block_on(client.approvals()).expect("approvals");
        let waiting = queue
            .iter()
            .find(|entry| entry.approval.id == approval)
            .expect("it is queued");
        assert_eq!(waiting.approval.status, ApprovalStatus::Pending);
        assert_eq!(waiting.session, Some(session));
        assert_eq!(waiting.call.as_deref(), Some("toolu_1"));
        assert_eq!(waiting.approval.agent, Some(AgentId::Liet));
        assert_eq!(waiting.approval.asked_at, Timestamp::from_unix_millis(NOW));

        block_on(client.answer(approval, Answer::approve())).expect("answered");
        let rest: Vec<_> = block_on(stream.collect());
        assert_eq!(
            rest.into_iter()
                .collect::<Result<Vec<_>, _>>()
                .expect("no error"),
            vec![say("approved"), TurnEvent::Done]
        );
        assert_eq!(status_of(&client, approval), ApprovalStatus::Approved);
        let guardrails = block_on(client.guardrails()).expect("guardrails");
        assert_eq!(
            guardrails,
            GuardrailsView::default(),
            "a one-time approval adds no rule"
        );
    }

    #[test]
    fn a_refusal_reaches_the_turn_and_keeps_its_reason() {
        let client = MockClient::empty(clock()).with_turn(vec![Step::Ask(ask())]);
        let session = open(&client, AgentId::Liet);
        let mut stream = client.turn(session, "go".to_owned());
        let (_, approval) = until_asked(&mut stream);

        block_on(client.answer(approval, Answer::refuse(Some("too risky".to_owned()))))
            .expect("answered");
        let rest: Vec<_> = block_on(stream.collect());
        assert_eq!(
            rest.into_iter()
                .collect::<Result<Vec<_>, _>>()
                .expect("no error"),
            vec![say("refused"), TurnEvent::Done]
        );
        assert_eq!(
            status_of(&client, approval),
            ApprovalStatus::Refused {
                reason: "too risky".to_owned()
            }
        );
    }

    #[test]
    fn a_refusal_without_a_reason_says_what_the_daemon_says() {
        let client = MockClient::empty(clock()).with_turn(vec![Step::Ask(ask())]);
        let session = open(&client, AgentId::Liet);
        let mut stream = client.turn(session, "go".to_owned());
        let (_, approval) = until_asked(&mut stream);

        block_on(client.answer(approval, Answer::refuse(None))).expect("answered");
        assert_eq!(
            status_of(&client, approval),
            ApprovalStatus::Refused {
                reason: "Pedro said no".to_owned()
            }
        );
    }

    #[test]
    fn an_approval_is_answered_once_and_an_expired_one_is_gone() {
        let client = MockClient::demo(clock());
        let queue = block_on(client.approvals()).expect("approvals");
        let id_of = |status: &ApprovalStatus| {
            queue
                .iter()
                .find(|entry| &entry.approval.status == status)
                .expect("seeded")
                .approval
                .id
        };

        let pending = id_of(&ApprovalStatus::Pending);
        block_on(client.answer(pending, Answer::approve())).expect("first answer");
        assert!(matches!(
            block_on(client.answer(pending, Answer::approve())),
            Err(ClientError::Conflict { .. })
        ));
        assert!(matches!(
            block_on(client.answer(id_of(&ApprovalStatus::Expired), Answer::approve())),
            Err(ClientError::Gone { .. })
        ));
        assert!(matches!(
            block_on(client.answer(approval_id(9_999), Answer::approve())),
            Err(ClientError::NotFound { .. })
        ));
    }

    #[test]
    fn the_demo_turn_asks_to_run_the_tests() {
        let client = MockClient::demo(clock());
        let sessions = block_on(client.sessions()).expect("sessions");
        let liet = sessions
            .iter()
            .find(|s| s.agent == AgentId::Liet && s.opened_by == Opener::Pedro)
            .expect("seeded");
        let mut stream = client.turn(liet.id, "go".to_owned());

        let (before, approval) = until_asked(&mut stream);
        assert!(
            before
                .iter()
                .any(|e| matches!(e, TurnEvent::Reasoning { .. }))
        );
        assert!(
            before
                .iter()
                .any(|e| matches!(e, TurnEvent::ToolStarted { call } if call.name == "shell"))
        );

        block_on(client.answer(approval, Answer::approve())).expect("answered");
        let rest: Vec<_> = block_on(stream.collect());
        assert!(matches!(rest.last(), Some(Ok(TurnEvent::Done))));
        assert!(rest.iter().any(|e| matches!(e, Ok(TurnEvent::Call(_)))));
    }

    #[test]
    fn only_a_session_with_a_proposed_end_that_pedro_opened_can_be_ended() {
        let client = MockClient::demo(clock());
        let sessions = block_on(client.sessions()).expect("sessions");
        let working = sessions
            .iter()
            .find(|s| s.stage == Stage::Working && s.opened_by == Opener::Pedro)
            .expect("seeded");
        let free = sessions
            .iter()
            .find(|s| s.opened_by == Opener::FreeAgent)
            .expect("seeded");
        let proposed = sessions
            .iter()
            .find(|s| matches!(s.stage, Stage::EndProposed { .. }))
            .expect("seeded");

        assert!(matches!(
            block_on(client.end_session(working.id)),
            Err(ClientError::Conflict { .. })
        ));
        assert!(matches!(
            block_on(client.end_session(free.id)),
            Err(ClientError::Conflict { .. })
        ));
        assert!(matches!(
            block_on(client.end_session(SessionId::random())),
            Err(ClientError::NotFound { .. })
        ));

        let ended = block_on(client.end_session(proposed.id)).expect("ended");
        assert_eq!(
            ended,
            EndedSession {
                closed: proposed.id,
                cost: proposed.cost.clone()
            }
        );
        let left = block_on(client.sessions()).expect("sessions");
        assert!(left.iter().all(|s| s.id != proposed.id));
    }

    #[test]
    fn the_free_agent_opened_session_is_not_ended_by_pedro() {
        let id = SessionId::random();
        let client = MockClient::empty(clock()).with_session(SessionView {
            id,
            agent: AgentId::Liet,
            objective: "background".to_owned(),
            project: PathBuf::from("/work"),
            opened_by: Opener::FreeAgent,
            opened_at: Timestamp::from_unix_millis(NOW),
            stage: Stage::EndProposed {
                summary: "done".to_owned(),
            },
            cost: Cost::default().to_string(),
            context_window: None,
        });
        assert!(matches!(
            block_on(client.end_session(id)),
            Err(ClientError::Forbidden { .. })
        ));
    }

    #[test]
    fn a_new_turn_takes_a_proposed_end_back_to_work() {
        // The empty daemon's unscripted turn ends by itself; the demo turn would wait on Pedro.
        let id = SessionId::random();
        let client = MockClient::empty(clock()).with_session(SessionView {
            id,
            agent: AgentId::Duncan,
            objective: "review".to_owned(),
            project: PathBuf::from("/work"),
            opened_by: Opener::Pedro,
            opened_at: Timestamp::from_unix_millis(NOW),
            stage: Stage::EndProposed {
                summary: "done".to_owned(),
            },
            cost: Cost::default().to_string(),
            context_window: None,
        });

        assert!(events(&client, id).iter().all(Result::is_ok));
        let after = block_on(client.sessions()).expect("sessions");
        assert_eq!(after[0].stage, Stage::Working);
    }

    #[test]
    fn a_persistent_approval_adds_a_rule_tied_to_the_agent_that_asked() {
        let client = MockClient::empty(clock()).with_turn(vec![Step::Ask(ask())]);
        let session = open(&client, AgentId::Liet);
        let mut stream = client.turn(session, "go".to_owned());
        let (_, approval) = until_asked(&mut stream);

        let answered =
            block_on(client.answer(approval, Answer::approve_always())).expect("answered");
        let rule = answered
            .rule
            .expect("a persistent approval returns its rule");
        assert_eq!(answered.answered, approval);
        assert_eq!(rule.effect, Effect::Allow);
        assert_eq!(rule.actions, vec![ActionKind::Run]);
        assert_eq!(rule.under, Some(PathBuf::from("/work/project")));
        assert_eq!(rule.command.as_deref(), Some("cargo test"));

        let guardrails = block_on(client.guardrails()).expect("guardrails");
        assert_eq!(
            guardrails.agents,
            vec![AgentRule {
                agent: AgentId::Liet,
                rule,
                approval
            }]
        );
        assert_eq!(
            guardrails.rules,
            Vec::<Rule>::new(),
            "the base is untouched"
        );
        assert_eq!(status_of(&client, approval), ApprovalStatus::Approved);

        let rest: Vec<_> = block_on(stream.collect());
        assert_eq!(
            rest.into_iter()
                .collect::<Result<Vec<_>, _>>()
                .expect("no error"),
            vec![say("approved"), TurnEvent::Done],
            "the turn goes on as with any approval"
        );
    }

    #[test]
    fn a_persistent_refusal_adds_a_deny_rule_tied_to_the_agent_that_asked() {
        let client = MockClient::empty(clock()).with_turn(vec![Step::Ask(ask())]);
        let session = open(&client, AgentId::Liet);
        let mut stream = client.turn(session, "go".to_owned());
        let (_, approval) = until_asked(&mut stream);

        let answered = block_on(client.answer(
            approval,
            Answer::refuse_always(Some("too risky".to_owned())),
        ))
        .expect("answered");
        let rule = answered
            .rule
            .expect("a persistent refusal returns its rule");
        assert_eq!(rule.effect, Effect::Deny);
        assert_eq!(rule.actions, vec![ActionKind::Run]);
        assert_eq!(rule.command.as_deref(), Some("cargo test"));
        assert_eq!(
            rule.reason.as_deref(),
            Some("refused as persistent: too risky")
        );

        let guardrails = block_on(client.guardrails()).expect("guardrails");
        assert_eq!(
            guardrails.agents,
            vec![AgentRule {
                agent: AgentId::Liet,
                rule,
                approval
            }]
        );
        assert_eq!(
            status_of(&client, approval),
            ApprovalStatus::Refused {
                reason: "too risky".to_owned()
            }
        );
        let rest: Vec<_> = block_on(stream.collect());
        assert!(rest.iter().all(Result::is_ok));
    }

    #[test]
    fn only_the_approval_of_an_action_with_an_agent_and_an_action_can_be_persistent() {
        let client = MockClient::demo(clock());
        let queue = block_on(client.approvals()).expect("approvals");
        let project_rule = queue
            .iter()
            .find(|entry| entry.approval.kind == ApprovalKind::ProjectRule)
            .expect("seeded")
            .approval
            .id;
        assert!(matches!(
            block_on(client.answer(project_rule, Answer::approve_always())),
            Err(ClientError::Invalid { .. })
        ));

        // An action queued from outside has no action behind it to turn into a rule.
        let queued = ApprovalView {
            approval: Approval {
                id: approval_id(7),
                kind: ApprovalKind::Action,
                agent: Some(AgentId::Liet),
                what: "write somewhere".to_owned(),
                why: "no action behind it".to_owned(),
                asked_at: Timestamp::from_unix_millis(NOW),
                status: ApprovalStatus::Pending,
            },
            session: None,
            call: None,
        };
        let client = MockClient::empty(clock()).with_approval(queued);
        assert!(matches!(
            block_on(client.answer(approval_id(7), Answer::approve_always())),
            Err(ClientError::Invalid { .. })
        ));
        assert!(block_on(client.answer(approval_id(7), Answer::approve())).is_ok());
    }

    #[test]
    fn a_session_replays_its_history_and_an_unknown_one_is_not_found() {
        let client = MockClient::demo(clock());
        let sessions = block_on(client.sessions()).expect("sessions");
        let iroh = sessions
            .iter()
            .find(|s| s.objective == "learn about iroh")
            .expect("the demo has it");

        let history = block_on(client.replay(iroh.id)).expect("it replays");
        assert!(matches!(history.first(), Some(Replay::User { .. })));
        assert!(matches!(
            history.last(),
            Some(Replay::Event {
                event: TurnEvent::Done,
                ..
            })
        ));
        let started = history
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    Replay::Event {
                        event: TurnEvent::ToolStarted { .. },
                        ..
                    }
                )
            })
            .count();
        assert_eq!(started, 5);
        assert!(history.iter().any(|item| matches!(
            item,
            Replay::Event {
                event: TurnEvent::Call(_),
                ..
            }
        )));

        // A session nobody scripted has nothing to replay, and one that does not exist is not
        // found.
        let unknown = SessionId::random();
        let client = MockClient::empty(clock());
        assert_eq!(
            block_on(client.replay(unknown)),
            Err(ClientError::NotFound {
                what: format!("session {unknown}")
            })
        );
        let opened = open(&client, AgentId::Liet);
        assert_eq!(block_on(client.replay(opened)), Ok(Vec::new()));
    }

    #[test]
    fn the_demo_has_a_history_with_a_failed_and_a_refused_call() {
        let client = MockClient::demo(clock());
        let sessions = block_on(client.sessions()).expect("sessions");
        let duncan = sessions
            .iter()
            .find(|s| s.agent == AgentId::Duncan)
            .expect("Duncan has one");
        let history = block_on(client.replay(duncan.id)).expect("it replays");
        let outcomes: Vec<_> = history
            .iter()
            .filter_map(|item| match item {
                Replay::Event {
                    event: TurnEvent::ToolFinished { outcome, .. },
                    ..
                } => Some(*outcome),
                _ => None,
            })
            .collect();
        assert!(outcomes.contains(&Outcome::Failed));
        assert!(outcomes.contains(&Outcome::Refused));
    }
}
