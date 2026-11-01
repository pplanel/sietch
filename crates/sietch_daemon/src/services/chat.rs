//! The Chat service: Pedro asks an agent, and its free agent answers.
//!
//! Over HTTP, `POST /query` with a body `{"agent": "liet", "query":
//! "..."}` answers as a server-sent event stream: `reasoning` and `text` events carry `{"text":
//! "..."}` fragments, `tool` events say `{"name", "outcome": "ran" | "failed" | "refused",
//! "reason"}` for each tool used, then a `done` event ends a complete answer, or an `error` event,
//! `{"error": "..."}`, ends one that broke off. When the service stops, the open streams end; the
//! answers behind them are still read to their end and recorded.

mod served;

use std::{convert::Infallible, sync::Arc};

use axum::{
    Json, Router,
    extract::{State, rejection::JsonRejection},
    http::StatusCode,
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::post,
};
use futures::{StreamExt, stream, stream::BoxStream};
use serde::Deserialize;
use serde_json::json;
pub use served::{Served, ServedError};
use sietch_agents::{
    AnswerEvent, FreeAgent, FreeAgentSessionTools, Query, Sessions, Setting, ToolOutcome,
};
use sietch_common::{AgentId, error_chain};
use sietch_transport::HttpRoutes;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::{Health, HttpService, Service, ServiceContext, ServiceError, ServiceSpec};

/// How many answer events wait for a slow client before the turn waits for it.
const ANSWER_BUFFER: usize = 32;

/// Answers queries to the agents this daemon serves.
#[derive(Debug, Clone)]
pub struct ChatService {
    agent: FreeAgent,
    served: Served,
    sessions: Option<Sessions>,
    /// Fires when the service stops, ending the answers it is streaming.
    stopping: CancellationToken,
}

impl ChatService {
    /// The service, answering queries to the `served` agents with `agent`.
    #[must_use]
    pub fn new(agent: FreeAgent, served: Served) -> Self {
        Self {
            agent,
            served,
            sessions: None,
            stopping: CancellationToken::new(),
        }
    }

    /// This service with the free agent's session tools over `sessions`: it opens, lists and
    /// closes sessions while it answers.
    #[must_use]
    pub fn with_sessions(mut self, sessions: Sessions) -> Self {
        self.sessions = Some(sessions);
        self
    }
}

impl Service for ChatService {
    type Spec = ServiceSpec;

    fn name(&self) -> &'static str {
        "chat"
    }

    async fn run(
        &self,
        cx: ServiceContext<ServiceSpec>,
        cancel: CancellationToken,
    ) -> Result<(), ServiceError> {
        cx.reporter.ready();
        cx.reporter.report_until(&Health::up(), &cancel).await;
        self.stopping.cancel();
        Ok(())
    }
}

impl HttpService for ChatService {
    fn routes(&self) -> HttpRoutes {
        HttpRoutes::protected(
            Router::new()
                .route("/query", post(query))
                .with_state(self.clone()),
        )
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct QueryBody {
    agent: AgentId,
    query: String,
}

/// The agent asked for is not one this daemon serves.
#[derive(Debug, thiserror::Error)]
#[error("this daemon does not serve {0}")]
struct NotServed(AgentId);

async fn query(
    State(state): State<ChatService>,
    body: Result<Json<QueryBody>, JsonRejection>,
) -> Response {
    let (agent, query) = match body {
        Ok(Json(body)) => {
            if !state.served.contains(body.agent) {
                return failure(StatusCode::NOT_FOUND, &NotServed(body.agent));
            }
            match Query::parse(body.query) {
                Ok(query) => (body.agent, query),
                Err(error) => return failure(StatusCode::BAD_REQUEST, &error),
            }
        }
        Err(rejection) => return failure(rejection.status(), &rejection),
    };
    let mut setting = Setting::default();
    if let Some(sessions) = &state.sessions {
        setting.tools = Some(Arc::new(FreeAgentSessionTools::new(sessions.clone())));
    }
    match state.agent.query_in(agent, query, setting).await {
        Ok(answer) => streamed(answer, &state.stopping),
        Err(error) => {
            tracing::error!(error = %error_chain(&error), "could not start the query");
            failure(StatusCode::INTERNAL_SERVER_ERROR, &error)
        }
    }
}

/// `answer` streamed to the client as server-sent events, until `stopping` fires. The answer is
/// read to its end even when the client leaves or the stream ends.
pub(super) fn streamed<E: std::error::Error + Send + 'static>(
    answer: BoxStream<'static, Result<AnswerEvent, E>>,
    stopping: &CancellationToken,
) -> Response {
    let (client, events) = mpsc::channel(ANSWER_BUFFER);
    // Detached on purpose: the turn outlives the request, so an answer whose client left is still
    // read to its end and recorded. Its errors are logged and recorded inside.
    tokio::spawn(relay(answer, client));
    let events = stream::unfold(events, |mut events| async move {
        events
            .recv()
            .await
            .map(|event| (Ok::<_, Infallible>(event), events))
    })
    .take_until(stopping.clone().cancelled_owned());
    Sse::new(events)
        .keep_alive(KeepAlive::default())
        .into_response()
}

/// Read `answer` (a query's, or a session's turn) to its end, so it is recorded, forwarding each
/// event to `client` while it listens.
pub(super) async fn relay<E: std::error::Error>(
    mut answer: BoxStream<'static, Result<AnswerEvent, E>>,
    client: mpsc::Sender<Event>,
) {
    let mut listening = true;
    while let Some(item) = answer.next().await {
        let Some(event) = event(item) else {
            continue;
        };
        if listening && client.send(event).await.is_err() {
            listening = false;
            tracing::debug!("the client left; finishing the answer so it is recorded");
        }
    }
}

pub(super) fn failure(status: StatusCode, error: &dyn std::error::Error) -> Response {
    (status, Json(json!({"error": error.to_string()}))).into_response()
}

/// The SSE event for one item of an answer; the bookkeeping items (each call's cost, the whole
/// conversation) are not sent.
fn event<E: std::error::Error>(item: Result<AnswerEvent, E>) -> Option<Event> {
    Some(match item {
        Ok(AnswerEvent::Call { .. } | AnswerEvent::Conversation(_)) => return None,
        Ok(AnswerEvent::Text(text)) => Event::default().event("text").data(fragment(&text)),
        Ok(AnswerEvent::Reasoning(text)) => {
            Event::default().event("reasoning").data(fragment(&text))
        }
        Ok(AnswerEvent::Tool { name, outcome }) => {
            let (outcome, reason) = match outcome {
                ToolOutcome::Ran => ("ran", None),
                ToolOutcome::Failed => ("failed", None),
                ToolOutcome::Refused(reason) => ("refused", Some(reason)),
            };
            Event::default()
                .event("tool")
                .data(json!({"name": name, "outcome": outcome, "reason": reason}).to_string())
        }
        Ok(AnswerEvent::Done) => Event::default().event("done").data("{}"),
        Err(error) => {
            let reason = error_chain(&error);
            tracing::error!(error = %reason, "the answer broke off");
            Event::default()
                .event("error")
                .data(json!({"error": reason}).to_string())
        }
    })
}

fn fragment(text: &str) -> String {
    json!({"text": text}).to_string()
}
