use std::{collections::VecDeque, sync::Arc};

use futures::{StreamExt, stream, stream::BoxStream};
use sietch_approvals::Approvals;
use sietch_common::{AgentId, Clock, QueryId, error_chain};
use sietch_context::{Context, ContextError};
use sietch_history::{HistoryEntry, HistoryError, HistoryEvent, HistoryWriter};
use sietch_model::{
    AssistantTurn, CallReport, Message, ModelError, ModelEvent, ModelProvider, ModelRequest,
    ModelStream, ToolCall, ToolResult,
};
use sietch_observability::{CallRecord, Cost, Observability, ObservabilityError};
use sietch_tools::Tools;
use sietch_voice::{Audio, Speech};

use crate::{
    Diary, Hook, Setting, Verdict, Voice,
    middleware::{guard, settle},
};

/// The most model calls one answer may take; a loop of tools past it is cut.
const MAX_TURNS: usize = 32;

/// What Pedro asks the free agent: non-blank text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query(String);

impl Query {
    /// The query `text`.
    ///
    /// # Errors
    /// [`QueryError::Blank`] when `text` is empty or only whitespace.
    pub fn parse(text: impl Into<String>) -> Result<Self, QueryError> {
        let text = text.into();
        if text.trim().is_empty() {
            return Err(QueryError::Blank);
        }
        Ok(Self(text))
    }

    /// The text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.0
    }
}

/// A query that cannot be asked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QueryError {
    /// The query has no text.
    #[error("the query is blank")]
    Blank,
}

/// One item of the free agent's answer, as it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswerEvent {
    /// A fragment of the answer.
    Text(String),
    /// A fragment of the summarized reasoning.
    Reasoning(String),
    /// A model call ended, the agent's or its voice's: what it cost and the reasoning it
    /// summarized (none for the voice).
    Call {
        /// Its cost.
        cost: Cost,
        /// Its summarized reasoning.
        reasoning: String,
    },
    /// The whole conversation as it stands after the answer, ready to continue; just before
    /// [`Self::Done`].
    Conversation(Vec<Message>),
    /// The agent used a tool, or was refused one.
    Tool {
        /// The tool.
        name: String,
        /// How it went.
        outcome: ToolOutcome,
    },
    /// The agent said something aloud, right after its `speak` tool ran: the words and the audio
    /// for the client to play.
    Speech {
        /// The words said.
        text: String,
        /// How they sound.
        audio: Audio,
    },
    /// The answer is complete, and it and its calls are recorded.
    Done,
}

/// How a tool call went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolOutcome {
    /// It ran and succeeded.
    Ran,
    /// It ran, or tried to, and failed.
    Failed,
    /// A hook refused it, and why.
    Refused(String),
}

/// The free agent's answer, as it arrives. An error is the last item.
pub type Answer = BoxStream<'static, Result<AnswerEvent, AgentError>>;

/// Why a query was not answered, or not recorded.
#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    /// The call could not be assembled, for instance because the agent's key is missing.
    #[error("could not assemble the call")]
    Context(#[source] ContextError),
    /// History could not be written.
    #[error("could not write to history")]
    History(#[source] HistoryError),
    /// The model call failed.
    #[error("the model call failed")]
    Model(#[source] ModelError),
    /// The model reply ended without reporting its usage.
    #[error("the model reply ended before it finished")]
    Unfinished,
    /// The model kept calling tools past the limit of calls for one answer.
    #[error("the answer took more than {MAX_TURNS} model calls")]
    TooManyTurns,
    /// The model call could not be recorded.
    #[error("could not record the model call")]
    Observability(#[source] ObservabilityError),
}

/// An agent outside any session, answering each query from a fresh context.
///
/// No conversation is carried between queries (ADR 0006). With tools, a query may take several
/// model calls: each round of tool calls goes through the hooks, runs, and its results go back to
/// the model.
#[derive(Debug, Clone)]
pub struct FreeAgent {
    context: Context,
    model: Arc<dyn ModelProvider>,
    history: Arc<dyn HistoryWriter>,
    observability: Observability,
    clock: Arc<dyn Clock>,
    tools: Option<Tools>,
    diary: Option<Diary>,
    voice: Option<Voice>,
    approvals: Option<Approvals>,
    hooks: Vec<Arc<dyn Hook>>,
}

impl FreeAgent {
    /// A free agent assembling its calls with `context`, calling `model`, writing to `history`,
    /// recording calls with `observability`, and reading the time from `clock`. It has no tools
    /// until [`Self::with_tools`].
    #[must_use]
    pub fn new(
        context: Context,
        model: Arc<dyn ModelProvider>,
        history: Arc<dyn HistoryWriter>,
        observability: Observability,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            context,
            model,
            history,
            observability,
            clock,
            tools: None,
            diary: None,
            voice: None,
            approvals: None,
            hooks: Vec::new(),
        }
    }

    /// This agent with the base `tools`, offered on every call (ADR 0003). Their guardrails
    /// come with them, judging each call ahead of every other hook, so a tool never runs
    /// unjudged.
    #[must_use]
    pub fn with_tools(mut self, tools: Tools) -> Self {
        self.tools = Some(tools);
        self
    }

    /// This agent asking Pedro through `approvals` when the guardrails leave an action to him,
    /// instead of refusing it.
    #[must_use]
    pub fn with_approvals(mut self, approvals: Approvals) -> Self {
        self.approvals = Some(approvals);
        self
    }

    /// This agent with its diary tools: it writes its diary outside the conversation and searches
    /// it on demand, what it finds coming at the end of its context (ADR 0005).
    #[must_use]
    pub fn with_diary(mut self, diary: Diary) -> Self {
        self.diary = Some(diary);
        self
    }

    /// This agent with a `voice`: its `speak` tool, offered on every call, says something aloud
    /// when the guardrails allow a `speak`. The audio comes in the answer and the words go to
    /// history; each thing said goes to the ledger as a call.
    #[must_use]
    pub fn with_voice(mut self, voice: Voice) -> Self {
        self.voice = Some(voice);
        self
    }

    /// This agent with `hook` added after the ones it already has.
    #[must_use]
    pub fn with_hook(mut self, hook: Arc<dyn Hook>) -> Self {
        self.hooks.push(hook);
        self
    }

    /// Ask `agent` the `query`. The query is written to history before the model is called; the
    /// answer streams back, each tool used is written as it happens, and when it ends the answer
    /// goes to history. Every model call goes to the ledger.
    /// The answer is recorded only if it is read to its end: dropping it early cancels the model
    /// call and records nothing more.
    ///
    /// # Errors
    /// [`AgentError::Context`] when the call cannot be assembled, for instance without the
    /// agent's key; nothing is then written and the model is not called.
    /// [`AgentError::History`] when the query cannot be written to history; the model is then
    /// not called. Later failures arrive in the answer, as its last item.
    pub async fn query(&self, agent: AgentId, query: Query) -> Result<Answer, AgentError> {
        self.query_in(agent, query, Setting::default()).await
    }

    /// Ask `agent` the `query` in `setting`: after its conversation, with its note in the prefix,
    /// for its project, with its tools. As [`Self::query`] otherwise.
    ///
    /// # Errors
    /// As [`Self::query`].
    #[tracing::instrument(skip_all, fields(query_id, %agent))]
    pub async fn query_in(
        &self,
        agent: AgentId,
        query: Query,
        setting: Setting,
    ) -> Result<Answer, AgentError> {
        let id = QueryId::random();
        tracing::Span::current().record("query_id", tracing::field::display(id));
        let mut request = self
            .context
            .continue_with(
                agent,
                &setting.conversation,
                query.text(),
                setting.note.as_deref(),
            )
            .await
            .map_err(AgentError::Context)?;
        let mut specs = Vec::new();
        if self.tools.is_some() {
            specs.extend(Tools::specs());
        }
        if self.diary.is_some() {
            specs.extend(Diary::specs());
        }
        if self.voice.is_some() {
            specs.extend(Voice::specs());
        }
        if let Some(tools) = &setting.tools {
            specs.extend(tools.specs());
        }
        if !specs.is_empty() {
            request = request.with_tools(specs);
        }
        self.write(
            agent,
            id,
            HistoryEvent::Asked {
                text: query.text().to_owned(),
            },
        )
        .await
        .map_err(AgentError::History)?;
        for hook in &self.hooks {
            hook.before_turn(agent).await;
        }
        let reply = self.model.stream(request.clone());
        Ok(answer(Answering {
            id,
            agent,
            free_agent: self.clone(),
            setting: Arc::new(setting),
            request,
            reply,
            turn: AssistantTurn::default(),
            calls: 1,
            pending: VecDeque::new(),
            text: String::new(),
        }))
    }

    async fn write(
        &self,
        agent: AgentId,
        query: QueryId,
        event: HistoryEvent,
    ) -> Result<(), HistoryError> {
        let entry = HistoryEntry {
            query,
            agent,
            at: self.clock.now(),
            event,
        };
        self.history.write(entry).await
    }

    async fn record(
        &self,
        agent: AgentId,
        query: QueryId,
        setting: &Setting,
        report: CallReport,
    ) -> Result<CallRecord, ObservabilityError> {
        for hook in &self.hooks {
            hook.after_turn(agent, &report).await;
        }
        self.observability
            .record(agent, query, setting.session, self.clock.now(), report)
            .await
    }

    /// Run `call` through the hooks and the tools: the result for the model, how it went, and
    /// what was said aloud.
    async fn use_tool(&self, agent: AgentId, call: &ToolCall, setting: &Setting) -> Used {
        let mut refusal = None;
        let mut prepared = None;
        let mut words = None;
        let project = setting.project.as_deref();
        if let Some(tools) = self
            .tools
            .as_ref()
            .filter(|_| Tools::is_base_tool(&call.name))
        {
            match guard(tools, self.approvals.as_ref(), agent, call, project).await {
                Ok(ready) => prepared = Some(ready),
                Err(reason) => refusal = Some(reason),
            }
        }
        if let Some(voice) = self.voice.as_ref().filter(|_| Voice::handles(&call.name)) {
            match self.guard_speech(voice, agent, call, project).await {
                Ok(text) => words = Some((voice, text)),
                Err(reason) => refusal = Some(reason),
            }
        }
        for hook in self.hooks.iter().filter(|_| refusal.is_none()) {
            if let Verdict::Refuse(reason) = hook.before_tool(agent, call).await {
                refusal = Some(reason);
                break;
            }
        }
        let diary = self.diary.as_ref().filter(|_| Diary::handles(&call.name));
        let own = setting
            .tools
            .as_ref()
            .filter(|tools| tools.handles(&call.name));
        let mut spoken = None;
        let (result, outcome) = match (refusal, prepared, words, diary, own) {
            (Some(reason), ..) => (refused(call, reason.clone()), ToolOutcome::Refused(reason)),
            (None, Some(prepared), ..) => match &self.tools {
                Some(tools) => ran(tools.run_prepared(prepared).await),
                None => unreachable_tool(call),
            },
            (None, None, Some((voice, text)), ..) => match voice.speak(&text).await {
                Ok(speech) => {
                    spoken = Some((text, speech));
                    ran(said(call))
                }
                Err(reason) => ran(refused(call, reason)),
            },
            (None, None, None, Some(diary), _) => ran(diary.run(agent, call).await),
            (None, None, None, None, Some(tools)) => ran(tools.run(agent, call).await),
            (None, None, None, None, None) => unreachable_tool(call),
        };
        for hook in &self.hooks {
            hook.after_tool(agent, call, &result).await;
        }
        Used {
            result,
            outcome,
            spoken,
        }
    }

    /// The guardrails for a `speak` call: the words it may say, judged as a `speak` action for
    /// `project` and put to Pedro when only he can decide, or why it may not.
    async fn guard_speech(
        &self,
        voice: &Voice,
        agent: AgentId,
        call: &ToolCall,
        project: Option<&std::path::Path>,
    ) -> Result<String, String> {
        let text =
            Voice::words(call).map_err(|error| format!("invalid input for speak: {error}"))?;
        settle(
            voice.judge(agent, &text, project),
            self.approvals.as_ref(),
            agent,
            Voice::describe(&text),
        )
        .await?;
        Ok(text)
    }
}

/// What using a tool came to.
struct Used {
    /// The result for the model.
    result: ToolResult,
    /// How it went.
    outcome: ToolOutcome,
    /// The words said aloud and their speech, when the tool was `speak` and it spoke.
    spoken: Option<(String, Speech)>,
}

/// The result of a `speak` call that spoke.
fn said(call: &ToolCall) -> ToolResult {
    ToolResult {
        call_id: call.id.clone(),
        name: call.name.clone(),
        content: "said aloud".into(),
        is_error: false,
    }
}

/// A call to a tool this agent does not have.
fn unreachable_tool(call: &ToolCall) -> (ToolResult, ToolOutcome) {
    let reason = format!("this agent has no tool named {}", call.name);
    (refused(call, reason.clone()), ToolOutcome::Refused(reason))
}

/// A result that ran, with its outcome.
const fn ran(result: ToolResult) -> (ToolResult, ToolOutcome) {
    let outcome = if result.is_error {
        ToolOutcome::Failed
    } else {
        ToolOutcome::Ran
    };
    (result, outcome)
}

fn refused(call: &ToolCall, reason: String) -> ToolResult {
    ToolResult {
        call_id: call.id.clone(),
        name: call.name.clone(),
        content: reason,
        is_error: true,
    }
}

/// A query whose answer is streaming.
struct Answering {
    id: QueryId,
    agent: AgentId,
    free_agent: FreeAgent,
    /// Where the turn runs.
    setting: Arc<Setting>,
    /// The last request sent; the next one extends it.
    request: ModelRequest,
    reply: ModelStream,
    /// What the model has said in the current call.
    turn: AssistantTurn,
    /// How many model calls this answer has made.
    calls: usize,
    /// Events ready to hand out before reading the model again.
    pending: VecDeque<AnswerEvent>,
    /// The answer's text so far, across calls.
    text: String,
}

/// Why an answer broke off, with the events that were ready before it did: they are handed out
/// first, so nothing that was recorded (such as a call's cost) goes unreported.
struct Failure {
    error: Box<AgentError>,
    pending: VecDeque<AnswerEvent>,
}

impl Failure {
    /// The next item to hand out: a ready event, or at last the error.
    fn next(mut self) -> (Result<AnswerEvent, AgentError>, Option<Flow>) {
        match self.pending.pop_front() {
            Some(event) => (Ok(event), Some(Flow::Failed(self))),
            None => (Err(*self.error), None),
        }
    }
}

/// Where the answer's stream is.
enum Flow {
    Answering(Box<Answering>),
    /// It broke off: the events that were ready, then the error.
    Failed(Failure),
}

fn answer(answering: Answering) -> Answer {
    stream::unfold(
        Some(Flow::Answering(Box::new(answering))),
        |state| async move {
            let mut answering = match state? {
                Flow::Answering(answering) => *answering,
                Flow::Failed(failure) => return Some(failure.next()),
            };
            loop {
                if let Some(event) = answering.pending.pop_front() {
                    // `Done` is the last event: nothing follows it.
                    let next = (event != AnswerEvent::Done)
                        .then_some(Flow::Answering(Box::new(answering)));
                    return Some((Ok(event), next));
                }
                let item: Result<std::convert::Infallible, Failure> =
                    match answering.reply.next().await {
                        Some(Ok(ModelEvent::Text(text))) => {
                            // The text of a later call starts a new paragraph of the whole answer.
                            if answering.turn.text.is_empty() && !answering.text.is_empty() {
                                answering.text.push_str("\n\n");
                            }
                            answering.text.push_str(&text);
                            answering.turn.text.push_str(&text);
                            return Some((
                                Ok(AnswerEvent::Text(text)),
                                Some(Flow::Answering(Box::new(answering))),
                            ));
                        }
                        Some(Ok(ModelEvent::Reasoning(text))) => {
                            return Some((
                                Ok(AnswerEvent::Reasoning(text)),
                                Some(Flow::Answering(Box::new(answering))),
                            ));
                        }
                        Some(Ok(ModelEvent::ToolCall(call))) => {
                            answering.turn.tool_calls.push(call);
                            continue;
                        }
                        Some(Ok(ModelEvent::Native(native))) => {
                            answering.turn.native = Some(native);
                            continue;
                        }
                        Some(Ok(ModelEvent::Finished(report))) => {
                            if answering.turn.tool_calls.is_empty() {
                                match answering.finish(report).await {
                                    Ok(finished) => {
                                        answering = finished;
                                        continue;
                                    }
                                    Err(error) => Err(error),
                                }
                            } else {
                                match answering.use_tools(report).await {
                                    Ok(next) => {
                                        answering = next;
                                        continue;
                                    }
                                    Err(error) => Err(error),
                                }
                            }
                        }
                        Some(Err(error)) => Err(answering.fail(AgentError::Model(error)).await),
                        None => Err(answering.fail(AgentError::Unfinished).await),
                    };
                let Err(failure) = item;
                return Some(failure.next());
            }
        },
    )
    .boxed()
}

impl Answering {
    /// Record the call, run the turn's tool calls, and open the next call with their results.
    async fn use_tools(mut self, report: CallReport) -> Result<Self, Failure> {
        match self
            .free_agent
            .record(self.agent, self.id, &self.setting, report)
            .await
        {
            Ok(record) => self.pending.push_back(AnswerEvent::Call {
                cost: record.cost,
                reasoning: record.reasoning,
            }),
            Err(error) => return Err(self.fail(AgentError::Observability(error)).await),
        }
        if self.calls >= MAX_TURNS {
            return Err(self.fail(AgentError::TooManyTurns).await);
        }
        let turn = std::mem::take(&mut self.turn);
        let mut results = Vec::new();
        // In order: a later call may depend on an earlier one, such as a read after a write.
        for call in &turn.tool_calls {
            let Used {
                result,
                outcome,
                spoken,
            } = self
                .free_agent
                .use_tool(self.agent, call, &self.setting)
                .await;
            let used = HistoryEvent::UsedTool {
                name: call.name.clone(),
                input: call.input.clone(),
                outcome: result.content.clone(),
                is_error: result.is_error,
            };
            if let Err(error) = self.free_agent.write(self.agent, self.id, used).await {
                return Err(self.fail(AgentError::History(error)).await);
            }
            self.pending.push_back(AnswerEvent::Tool {
                name: call.name.clone(),
                outcome,
            });
            if let Some((text, speech)) = spoken {
                self = self.spoke(text, speech).await?;
            }
            results.push(result);
        }
        self.request = self
            .request
            .clone()
            .then(Message::Assistant(turn))
            .then(Message::ToolResults(results));
        for hook in &self.free_agent.hooks {
            hook.before_turn(self.agent).await;
        }
        self.reply = self.free_agent.model.stream(self.request.clone());
        self.calls += 1;
        Ok(self)
    }

    /// Hand out what was said aloud and record its cost in the ledger, as a call of its own.
    async fn spoke(mut self, text: String, speech: Speech) -> Result<Self, Failure> {
        let Speech {
            audio,
            model,
            usage,
        } = speech;
        self.pending.push_back(AnswerEvent::Speech { text, audio });
        let report = CallReport {
            model,
            usage,
            reasoning: String::new(),
        };
        let recorded = self
            .free_agent
            .observability
            .record(
                self.agent,
                self.id,
                self.setting.session,
                self.free_agent.clock.now(),
                report,
            )
            .await;
        match recorded {
            Ok(record) => {
                self.pending.push_back(AnswerEvent::Call {
                    cost: record.cost,
                    reasoning: record.reasoning,
                });
                Ok(self)
            }
            Err(error) => Err(self.fail(AgentError::Observability(error)).await),
        }
    }

    /// Record the whole answer in history and the last call in the ledger, attempting both;
    /// then the last events: the call, the whole conversation, and done.
    async fn finish(mut self, report: CallReport) -> Result<Self, Failure> {
        let answered = self
            .free_agent
            .write(
                self.agent,
                self.id,
                HistoryEvent::Answered {
                    text: self.text.clone(),
                },
            )
            .await
            .map_err(AgentError::History);
        let recorded = self
            .free_agent
            .record(self.agent, self.id, &self.setting, report)
            .await
            .map_err(AgentError::Observability);
        let record = match (answered, recorded) {
            (Err(history), Err(ledger)) => {
                tracing::error!(error = %error_chain(&ledger), "could not record the model call");
                return Err(self.broke_off(history));
            }
            (Err(error), Ok(record)) => {
                // The call is in the ledger: report it before the error.
                self.pending.push_back(AnswerEvent::Call {
                    cost: record.cost,
                    reasoning: record.reasoning,
                });
                return Err(self.broke_off(error));
            }
            (Ok(()), Err(error)) => return Err(self.broke_off(error)),
            (Ok(()), Ok(record)) => record,
        };
        let mut conversation = self.request.messages().to_vec();
        conversation.push(Message::Assistant(std::mem::take(&mut self.turn)));
        self.pending.extend([
            AnswerEvent::Call {
                cost: record.cost,
                reasoning: record.reasoning,
            },
            AnswerEvent::Conversation(conversation),
            AnswerEvent::Done,
        ]);
        Ok(self)
    }

    /// The answer broken off with `error`, keeping the events that were ready.
    fn broke_off(self, error: AgentError) -> Failure {
        Failure {
            error: Box::new(error),
            pending: self.pending,
        }
    }

    /// Record in history that the answer broke off with `error`; the failure to report.
    async fn fail(self, error: AgentError) -> Failure {
        let Self {
            id,
            agent,
            free_agent,
            text,
            pending,
            ..
        } = self;
        let reason = error_chain(&error);
        if let Err(history) = free_agent
            .write(
                agent,
                id,
                HistoryEvent::Failed {
                    partial: text,
                    reason,
                },
            )
            .await
        {
            tracing::error!(error = %error_chain(&history), "could not write the failed answer to history");
        }
        Failure {
            error: Box::new(error),
            pending,
        }
    }
}

#[cfg(test)]
mod tests {
    use futures::{FutureExt, StreamExt, future::BoxFuture};
    use sietch_common::{FixedClock, Timestamp};
    use sietch_history::InMemoryHistory;
    use sietch_model::{ModelId, ModelRequest, ScriptedModel, Usage};
    use sietch_observability::{InMemoryLedger, PriceTable};

    use super::*;

    const AT: Timestamp = Timestamp::from_unix_millis(1_761_523_200_000);

    struct World {
        model: Arc<ScriptedModel>,
        history: Arc<InMemoryHistory>,
        ledger: Arc<InMemoryLedger>,
        agent: FreeAgent,
    }

    fn model_id() -> ModelId {
        test_support::model_id().unwrap()
    }

    fn prices() -> PriceTable {
        test_support::prices().unwrap()
    }

    /// Liet and Duncan have a key and an identity; Thufir has neither.
    async fn context() -> Context {
        let imported = [
            (AgentId::Liet, "I am Liet."),
            (AgentId::Duncan, "I am Duncan."),
        ];
        Context::new(test_support::identity(&imported, &[]).await.unwrap())
    }

    async fn world(model: ScriptedModel) -> World {
        let model = Arc::new(model);
        let history = Arc::new(InMemoryHistory::default());
        let ledger = Arc::new(InMemoryLedger::default());
        let agent = FreeAgent::new(
            context().await,
            model.clone(),
            history.clone(),
            Observability::new(prices(), ledger.clone()),
            Arc::new(FixedClock::at(AT)),
        );
        World {
            model,
            history,
            ledger,
            agent,
        }
    }

    fn finished(model: ModelId) -> ModelEvent {
        ModelEvent::Finished(CallReport {
            model,
            usage: Usage {
                input_tokens: 10,
                output_tokens: 20,
                cache_read_tokens: 30,
                cache_write_tokens: 40,
            },
            reasoning: "Pedro wants a name.".into(),
        })
    }

    fn query(text: &str) -> Query {
        Query::parse(text).unwrap()
    }

    async fn collect(answer: Answer) -> Vec<Result<AnswerEvent, AgentError>> {
        answer.collect().await
    }

    #[tokio::test]
    async fn streams_the_answer_and_records_query_answer_and_call() {
        let world = world(ScriptedModel::new().reply([
            Ok(ModelEvent::Reasoning("Pedro wants a name.".into())),
            Ok(ModelEvent::Text("I am ".into())),
            Ok(ModelEvent::Text("Liet.".into())),
            Ok(finished(model_id())),
        ]))
        .await;

        let answer = world
            .agent
            .query(AgentId::Liet, query("Who are you?"))
            .await
            .unwrap();
        let events: Vec<_> = collect(answer)
            .await
            .into_iter()
            .map(Result::unwrap)
            .collect();

        assert_eq!(
            events,
            vec![
                AnswerEvent::Reasoning("Pedro wants a name.".into()),
                AnswerEvent::Text("I am ".into()),
                AnswerEvent::Text("Liet.".into()),
                AnswerEvent::Call {
                    cost: world.ledger.records()[0].cost,
                    reasoning: "Pedro wants a name.".into(),
                },
                AnswerEvent::Conversation(vec![
                    Message::User("Who are you?".into()),
                    Message::Assistant(AssistantTurn {
                        text: "I am Liet.".into(),
                        ..AssistantTurn::default()
                    }),
                ]),
                AnswerEvent::Done,
            ]
        );
        assert_eq!(
            world.model.requests(),
            vec![ModelRequest::new("Who are you?").with_system("I am Liet.")]
        );

        let entries = world.history.entries();
        let id = entries[0].query;
        assert_eq!(
            entries,
            vec![
                HistoryEntry {
                    query: id,
                    agent: AgentId::Liet,
                    at: AT,
                    event: HistoryEvent::Asked {
                        text: "Who are you?".into()
                    },
                },
                HistoryEntry {
                    query: id,
                    agent: AgentId::Liet,
                    at: AT,
                    event: HistoryEvent::Answered {
                        text: "I am Liet.".into()
                    },
                },
            ]
        );

        let records = world.ledger.records();
        assert_eq!(records.len(), 1);
        assert_eq!((records[0].query, records[0].agent), (id, AgentId::Liet));
        assert_eq!(records[0].reasoning, "Pedro wants a name.");
        assert_eq!(records[0].usage.cache_read_tokens, 30);
        // 10×5 + 20×25 + 30×0.5 + 40×6.25 = 815 dollars per million tokens
        assert_eq!(records[0].cost.to_string(), "$0.000815000000");
    }

    #[tokio::test]
    async fn each_query_gets_its_own_id_and_a_fresh_request() {
        let world = world(
            ScriptedModel::new()
                .reply([Ok(finished(model_id()))])
                .reply([Ok(finished(model_id()))]),
        )
        .await;

        collect(
            world
                .agent
                .query(AgentId::Liet, query("one"))
                .await
                .unwrap(),
        )
        .await;
        collect(
            world
                .agent
                .query(AgentId::Liet, query("two"))
                .await
                .unwrap(),
        )
        .await;

        assert_eq!(
            world.model.requests(),
            vec![
                ModelRequest::new("one").with_system("I am Liet."),
                ModelRequest::new("two").with_system("I am Liet.")
            ]
        );
        let entries = world.history.entries();
        assert_ne!(entries[0].query, entries[2].query);
    }

    #[tokio::test]
    async fn a_failed_reply_ends_the_answer_and_is_written_to_history() {
        let world = world(ScriptedModel::new().reply([
            Ok(ModelEvent::Text("I am".into())),
            Err(ModelError::Reply("connection reset".into())),
        ]))
        .await;

        let events = collect(
            world
                .agent
                .query(AgentId::Liet, query("Who are you?"))
                .await
                .unwrap(),
        )
        .await;

        assert!(matches!(events[0], Ok(AnswerEvent::Text(_))));
        assert!(matches!(events[1], Err(AgentError::Model(_))));
        assert_eq!(events.len(), 2);
        assert_eq!(
            world.history.entries()[1].event,
            HistoryEvent::Failed {
                partial: "I am".into(),
                reason: "the model call failed: the model reply failed: connection reset".into(),
            }
        );
        assert_eq!(world.ledger.records(), vec![]);
    }

    #[tokio::test]
    async fn a_reply_without_a_report_is_unfinished() {
        let world = world(ScriptedModel::new().reply([Ok(ModelEvent::Text("I".into()))])).await;

        let events = collect(
            world
                .agent
                .query(AgentId::Liet, query("Who?"))
                .await
                .unwrap(),
        )
        .await;

        assert!(matches!(events.last(), Some(Err(AgentError::Unfinished))));
        assert!(matches!(
            world.history.entries()[1].event,
            HistoryEvent::Failed { .. }
        ));
    }

    #[tokio::test]
    async fn an_unrecordable_call_still_writes_the_answer() {
        let other = ModelId::parse("unpriced").unwrap();
        let world = world(
            ScriptedModel::new().reply([Ok(ModelEvent::Text("hi".into())), Ok(finished(other))]),
        )
        .await;

        let events = collect(
            world
                .agent
                .query(AgentId::Liet, query("hello"))
                .await
                .unwrap(),
        )
        .await;

        assert!(matches!(
            events.last(),
            Some(Err(AgentError::Observability(
                ObservabilityError::UnpricedModel(_)
            )))
        ));
        assert_eq!(
            world.history.entries()[1].event,
            HistoryEvent::Answered { text: "hi".into() }
        );
    }

    #[derive(Debug)]
    struct BrokenHistory;

    impl HistoryWriter for BrokenHistory {
        fn write(&self, _entry: HistoryEntry) -> BoxFuture<'_, Result<(), HistoryError>> {
            futures::future::ready(Err(HistoryError::Write(std::io::Error::other("disk full"))))
                .boxed()
        }
    }

    #[tokio::test]
    async fn a_query_that_cannot_be_written_is_not_asked() {
        let model = Arc::new(ScriptedModel::new().reply([Ok(finished(model_id()))]));
        let agent = FreeAgent::new(
            context().await,
            model.clone(),
            Arc::new(BrokenHistory),
            Observability::new(prices(), Arc::new(InMemoryLedger::default())),
            Arc::new(FixedClock::at(AT)),
        );

        let result = agent.query(AgentId::Liet, query("hello")).await;

        assert!(matches!(result, Err(AgentError::History(_))));
        assert_eq!(model.requests(), vec![]);
    }

    #[tokio::test]
    async fn each_agent_is_asked_with_its_own_core_and_recorded_as_itself() {
        let world = world(
            ScriptedModel::new()
                .reply([Ok(finished(model_id()))])
                .reply([Ok(finished(model_id()))]),
        )
        .await;

        collect(
            world
                .agent
                .query(AgentId::Duncan, query("Hi"))
                .await
                .unwrap(),
        )
        .await;

        assert_eq!(
            world.model.requests(),
            vec![ModelRequest::new("Hi").with_system("I am Duncan.")]
        );
        assert_eq!(world.history.entries()[0].agent, AgentId::Duncan);
        assert_eq!(world.ledger.records()[0].agent, AgentId::Duncan);
    }

    #[tokio::test]
    async fn an_agent_without_a_key_is_not_asked() {
        let world = world(ScriptedModel::new().reply([Ok(finished(model_id()))])).await;

        let result = world.agent.query(AgentId::Thufir, query("Hi")).await;

        assert!(matches!(result, Err(AgentError::Context(_))));
        assert_eq!(world.model.requests(), vec![]);
        assert_eq!(world.history.entries(), vec![]);
    }

    #[test]
    fn a_blank_query_is_refused() {
        assert_eq!(Query::parse(" \n\t"), Err(QueryError::Blank));
        assert_eq!(Query::parse("hi").unwrap().text(), "hi");
    }
}
