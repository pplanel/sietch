//! The Sessions service: Pedro opens a session for an agent, drives its turns, lists what is open
//! and confirms the end its agent proposed.
//!
//! Over HTTP:
//! - `POST /sessions` with `{"agent": "liet", "objective": "...", "project": "/abs/path"}` opens
//!   one: 201 with `{"session": id}`.
//! - `GET /sessions` lists the open sessions, oldest first, each with its objective, project,
//!   opener, `stage` (`working`, or `end_proposed` with its `summary`) and cost.
//! - `GET /sessions/{id}` is one of them, with its summarized reasoning.
//! - `POST /sessions/{id}/turns` with `{"text": "..."}` runs a turn, streamed as the Chat service
//!   streams a query: 409 while another turn of it runs.
//! - `POST /sessions/{id}/end` confirms the end: 409 before its agent proposes it, 403 for a
//!   session Pedro did not open.
//! - `GET /costs/{agent}` is what the agent's sessions have cost, open and closed.
//!
//! What Pedro writes in a session reaches its logs only redacted, through the service's own
//! [`Logging`](crate::Logging).

use std::path::{Path as FsPath, PathBuf};

use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sietch_agents::{Objective, Opener, Query, Session, SessionError, Sessions, Stage};
use sietch_common::{AgentId, SessionId, Timestamp, error_chain};
use sietch_transport::HttpRoutes;
use tokio_util::sync::CancellationToken;

use super::{
    Served,
    chat::{failure, streamed},
};
use crate::{Health, HttpService, Logging, Service, ServiceContext, ServiceError, ServiceSpec};

/// Serves the sessions to Pedro.
#[derive(Debug, Clone)]
pub struct SessionsService {
    sessions: Sessions,
    served: Served,
    logging: Logging,
    /// Fires when the service stops, ending the turns it is streaming.
    stopping: CancellationToken,
}

impl SessionsService {
    /// The fields whose values a session's logs never show: what Pedro and the agent wrote.
    pub const REDACTED: &'static [&'static str] = &["text", "objective", "summary", "query"];

    /// The service over `sessions`, opening them only for the `served` agents, logging to the
    /// daemon's logger.
    #[must_use]
    pub fn new(sessions: Sessions, served: Served) -> Self {
        Self {
            sessions,
            served,
            logging: Logging::daemon(),
            stopping: CancellationToken::new(),
        }
    }

    /// This service, logging to `logging`: in the daemon, one that redacts
    /// [`REDACTED`](Self::REDACTED).
    #[must_use]
    pub fn with_logging(mut self, logging: Logging) -> Self {
        self.logging = logging;
        self
    }
}

impl Service for SessionsService {
    type Spec = ServiceSpec;

    fn name(&self) -> &'static str {
        "sessions"
    }

    fn logging(&self) -> Logging {
        self.logging.clone()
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

impl HttpService for SessionsService {
    fn routes(&self) -> HttpRoutes {
        HttpRoutes::protected(
            Router::new()
                .route("/sessions", post(open).get(list))
                .route("/sessions/{id}", get(show))
                .route("/sessions/{id}/turns", post(turn))
                .route("/sessions/{id}/end", post(end))
                .route("/costs/{agent}", get(cost))
                .with_state(self.clone()),
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenBody {
    agent: AgentId,
    objective: String,
    project: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TurnBody {
    text: String,
}

/// A session as listed: everything but its conversation, and its reasoning only when asked.
#[derive(Serialize)]
struct View<'a> {
    id: SessionId,
    agent: AgentId,
    objective: &'a str,
    project: &'a FsPath,
    opened_by: Opener,
    opened_at: Timestamp,
    #[serde(flatten)]
    stage: &'a Stage,
    cost: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning: Option<&'a [String]>,
}

impl<'a> View<'a> {
    fn of(session: &'a Session, with_reasoning: bool) -> Self {
        Self {
            id: session.id,
            agent: session.agent,
            objective: session.objective.text(),
            project: &session.project,
            opened_by: session.opened_by,
            opened_at: session.opened_at,
            stage: &session.stage,
            cost: session.cost.to_string(),
            reasoning: with_reasoning.then_some(session.reasoning.as_slice()),
        }
    }
}

/// The agent asked for is not one this daemon serves.
#[derive(Debug, thiserror::Error)]
#[error("this daemon does not serve {0}")]
struct NotServed(AgentId);

async fn open(
    State(service): State<SessionsService>,
    body: Result<Json<OpenBody>, JsonRejection>,
) -> Response {
    let body = match body {
        Ok(Json(body)) => body,
        Err(rejection) => return failure(rejection.status(), &rejection),
    };
    if !service.served.contains(body.agent) {
        return failure(StatusCode::NOT_FOUND, &NotServed(body.agent));
    }
    let opened = match Objective::parse(body.objective) {
        Ok(objective) => {
            service
                .sessions
                .open(body.agent, objective, body.project, Opener::Pedro)
                .await
        }
        Err(error) => Err(error),
    };
    match opened {
        Ok(id) => (StatusCode::CREATED, Json(json!({"session": id}))).into_response(),
        Err(error) => session_failure(&error),
    }
}

async fn list(State(service): State<SessionsService>) -> Response {
    match service.sessions.list() {
        Ok(open) => Json(
            open.iter()
                .map(|session| View::of(session, false))
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(error) => session_failure(&error),
    }
}

async fn show(State(service): State<SessionsService>, Path(id): Path<String>) -> Response {
    match SessionId::parse(&id)
        .map_err(SessionError::from)
        .and_then(|id| service.sessions.get(id))
    {
        Ok(session) => Json(View::of(&session, true)).into_response(),
        Err(error) => session_failure(&error),
    }
}

async fn turn(
    State(service): State<SessionsService>,
    Path(id): Path<String>,
    body: Result<Json<TurnBody>, JsonRejection>,
) -> Response {
    let text = match body {
        Ok(Json(body)) => match Query::parse(body.text) {
            Ok(text) => text,
            Err(error) => return failure(StatusCode::BAD_REQUEST, &error),
        },
        Err(rejection) => return failure(rejection.status(), &rejection),
    };
    let started = match SessionId::parse(&id).map_err(SessionError::from) {
        Ok(id) => service.sessions.turn(id, text).await,
        Err(error) => Err(error),
    };
    match started {
        Ok(turn) => streamed(turn, &service.stopping),
        Err(error) => session_failure(&error),
    }
}

async fn end(State(service): State<SessionsService>, Path(id): Path<String>) -> Response {
    let closed = match SessionId::parse(&id).map_err(SessionError::from) {
        Ok(id) => service.sessions.confirm_end(id, Opener::Pedro).await,
        Err(error) => Err(error),
    };
    match closed {
        Ok(session) => {
            Json(json!({"closed": session.id, "cost": session.cost.to_string()})).into_response()
        }
        Err(error) => session_failure(&error),
    }
}

async fn cost(State(service): State<SessionsService>, Path(agent): Path<AgentId>) -> Response {
    if !service.served.contains(agent) {
        return failure(StatusCode::NOT_FOUND, &NotServed(agent));
    }
    match service.sessions.agent_cost(agent) {
        Ok(cost) => Json(json!({"agent": agent, "cost": cost.to_string()})).into_response(),
        Err(error) => session_failure(&error),
    }
}

fn session_failure(error: &SessionError) -> Response {
    let status = match error {
        SessionError::NotFound(_) => StatusCode::NOT_FOUND,
        SessionError::BlankObjective | SessionError::NotAProject(_) => StatusCode::BAD_REQUEST,
        SessionError::Busy(_) | SessionError::EndNotProposed(_) => StatusCode::CONFLICT,
        SessionError::NotTheOpener { .. } => StatusCode::FORBIDDEN,
        SessionError::Agent(_) | SessionError::State(_) | SessionError::Key(_) => {
            tracing::error!(error = %error_chain(error), "the sessions failed");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    };
    failure(status, error)
}
