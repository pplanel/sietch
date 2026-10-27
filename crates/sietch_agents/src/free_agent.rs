use std::sync::Arc;

use futures::{StreamExt, stream, stream::BoxStream};
use sietch_common::{Clock, QueryId, error_chain};
use sietch_history::{HistoryEntry, HistoryError, HistoryEvent, HistoryWriter};
use sietch_model::{CallReport, ModelError, ModelEvent, ModelProvider, ModelRequest, ModelStream};
use sietch_observability::{Observability, ObservabilityError};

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
    /// The answer is complete, and it and its call are recorded.
    Done,
}

/// The free agent's answer, as it arrives. An error is the last item.
pub type Answer = BoxStream<'static, Result<AnswerEvent, AgentError>>;

/// Why a query was not answered, or not recorded.
#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    /// History could not be written.
    #[error("could not write to history")]
    History(#[source] HistoryError),
    /// The model call failed.
    #[error("the model call failed")]
    Model(#[source] ModelError),
    /// The model reply ended without reporting its usage.
    #[error("the model reply ended before it finished")]
    Unfinished,
    /// The model call could not be recorded.
    #[error("could not record the model call")]
    Observability(#[source] ObservabilityError),
}

/// An agent outside any session, answering each query from a fresh context: no conversation is
/// carried between queries (ADR 0006). Still without identity or tools.
#[derive(Debug, Clone)]
pub struct FreeAgent {
    model: Arc<dyn ModelProvider>,
    history: Arc<dyn HistoryWriter>,
    observability: Observability,
    clock: Arc<dyn Clock>,
}

impl FreeAgent {
    /// A free agent calling `model`, writing to `history`, recording calls with `observability`,
    /// and reading the time from `clock`.
    #[must_use]
    pub fn new(
        model: Arc<dyn ModelProvider>,
        history: Arc<dyn HistoryWriter>,
        observability: Observability,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            model,
            history,
            observability,
            clock,
        }
    }

    /// Answer `query`. The query is written to history before the model is called; the answer
    /// streams back, and when it ends the answer goes to history and the call to the ledger.
    /// The answer is recorded only if it is read to its end: dropping it early cancels the model
    /// call and records nothing more.
    ///
    /// # Errors
    /// [`AgentError::History`] when the query cannot be written to history; the model is then
    /// not called. Later failures arrive in the answer, as its last item.
    #[tracing::instrument(skip_all, fields(query_id))]
    pub async fn query(&self, query: Query) -> Result<Answer, AgentError> {
        let id = QueryId::random();
        tracing::Span::current().record("query_id", tracing::field::display(id));
        self.write(
            id,
            HistoryEvent::Asked {
                text: query.text().to_owned(),
            },
        )
        .await
        .map_err(AgentError::History)?;
        let reply = self.model.stream(ModelRequest::new(query.text()));
        Ok(answer(Answering {
            id,
            agent: self.clone(),
            reply,
            text: String::new(),
        }))
    }

    async fn write(&self, query: QueryId, event: HistoryEvent) -> Result<(), HistoryError> {
        let entry = HistoryEntry {
            query,
            at: self.clock.now(),
            event,
        };
        self.history.write(entry).await
    }

    async fn record(&self, query: QueryId, report: CallReport) -> Result<(), ObservabilityError> {
        self.observability
            .record(query, self.clock.now(), report)
            .await
            .map(drop)
    }
}

/// A query whose answer is streaming.
struct Answering {
    id: QueryId,
    agent: FreeAgent,
    reply: ModelStream,
    /// The answer so far.
    text: String,
}

fn answer(answering: Answering) -> Answer {
    stream::unfold(Some(answering), |state| async move {
        let mut answering = state?;
        let item = match answering.reply.next().await {
            Some(Ok(ModelEvent::Text(text))) => {
                answering.text.push_str(&text);
                return Some((Ok(AnswerEvent::Text(text)), Some(answering)));
            }
            Some(Ok(ModelEvent::Reasoning(text))) => {
                return Some((Ok(AnswerEvent::Reasoning(text)), Some(answering)));
            }
            Some(Ok(ModelEvent::Finished(report))) => answering.finish(report).await,
            Some(Err(error)) => Err(answering.fail(AgentError::Model(error)).await),
            None => Err(answering.fail(AgentError::Unfinished).await),
        };
        Some((item.map(|()| AnswerEvent::Done), None))
    })
    .boxed()
}

impl Answering {
    /// Record the whole answer in history and the call in the ledger, attempting both.
    async fn finish(self, report: CallReport) -> Result<(), AgentError> {
        let Self {
            id, agent, text, ..
        } = self;
        let answered = agent
            .write(id, HistoryEvent::Answered { text })
            .await
            .map_err(AgentError::History);
        let recorded = agent
            .record(id, report)
            .await
            .map_err(AgentError::Observability);
        match (answered, recorded) {
            (Err(history), Err(ledger)) => {
                tracing::error!(error = %error_chain(&ledger), "could not record the model call");
                Err(history)
            }
            (Err(error), Ok(())) | (Ok(()), Err(error)) => Err(error),
            (Ok(()), Ok(())) => Ok(()),
        }
    }

    /// Record in history that the answer broke off with `error`, and return `error`.
    async fn fail(self, error: AgentError) -> AgentError {
        let Self {
            id, agent, text, ..
        } = self;
        let reason = error_chain(&error);
        if let Err(history) = agent
            .write(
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
        error
    }
}

#[cfg(test)]
mod tests {
    use futures::{FutureExt, StreamExt, future::BoxFuture};
    use sietch_common::{FixedClock, Timestamp};
    use sietch_history::InMemoryHistory;
    use sietch_model::{ModelId, ScriptedModel, Usage};
    use sietch_observability::{InMemoryLedger, ModelPrice, PriceTable, UsdPerMillionTokens};

    use super::*;

    const AT: Timestamp = Timestamp::from_unix_millis(1_761_523_200_000);

    struct World {
        model: Arc<ScriptedModel>,
        history: Arc<InMemoryHistory>,
        ledger: Arc<InMemoryLedger>,
        agent: FreeAgent,
    }

    fn model_id() -> ModelId {
        ModelId::parse("claude-opus-5-5").unwrap()
    }

    fn prices() -> PriceTable {
        let price = |dollars| UsdPerMillionTokens::parse(dollars).unwrap();
        PriceTable::default().with(
            model_id(),
            ModelPrice {
                input: price("5"),
                output: price("25"),
                cache_read: price("0.50"),
                cache_write: price("6.25"),
            },
        )
    }

    fn world(model: ScriptedModel) -> World {
        let model = Arc::new(model);
        let history = Arc::new(InMemoryHistory::default());
        let ledger = Arc::new(InMemoryLedger::default());
        let agent = FreeAgent::new(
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
        ]));

        let answer = world.agent.query(query("Who are you?")).await.unwrap();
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
                AnswerEvent::Done,
            ]
        );
        assert_eq!(
            world.model.requests(),
            vec![ModelRequest::new("Who are you?")]
        );

        let entries = world.history.entries();
        let id = entries[0].query;
        assert_eq!(
            entries,
            vec![
                HistoryEntry {
                    query: id,
                    at: AT,
                    event: HistoryEvent::Asked {
                        text: "Who are you?".into()
                    },
                },
                HistoryEntry {
                    query: id,
                    at: AT,
                    event: HistoryEvent::Answered {
                        text: "I am Liet.".into()
                    },
                },
            ]
        );

        let records = world.ledger.records();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].query, id);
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
        );

        collect(world.agent.query(query("one")).await.unwrap()).await;
        collect(world.agent.query(query("two")).await.unwrap()).await;

        assert_eq!(
            world.model.requests(),
            vec![ModelRequest::new("one"), ModelRequest::new("two")]
        );
        let entries = world.history.entries();
        assert_ne!(entries[0].query, entries[2].query);
    }

    #[tokio::test]
    async fn a_failed_reply_ends_the_answer_and_is_written_to_history() {
        let world = world(ScriptedModel::new().reply([
            Ok(ModelEvent::Text("I am".into())),
            Err(ModelError::Reply("connection reset".into())),
        ]));

        let events = collect(world.agent.query(query("Who are you?")).await.unwrap()).await;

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
        let world = world(ScriptedModel::new().reply([Ok(ModelEvent::Text("I".into()))]));

        let events = collect(world.agent.query(query("Who?")).await.unwrap()).await;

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
        );

        let events = collect(world.agent.query(query("hello")).await.unwrap()).await;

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
            model.clone(),
            Arc::new(BrokenHistory),
            Observability::new(prices(), Arc::new(InMemoryLedger::default())),
            Arc::new(FixedClock::at(AT)),
        );

        let result = agent.query(query("hello")).await;

        assert!(matches!(result, Err(AgentError::History(_))));
        assert_eq!(model.requests(), vec![]);
    }

    #[test]
    fn a_blank_query_is_refused() {
        assert_eq!(Query::parse(" \n\t"), Err(QueryError::Blank));
        assert_eq!(Query::parse("hi").unwrap().text(), "hi");
    }
}
