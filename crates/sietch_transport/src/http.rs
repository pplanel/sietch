//! The HTTP transport for clients.
//!
//! `POST /query` with `Authorization: Bearer <token>` and a body `{"agent": "liet", "query":
//! "..."}` answers as a server-sent event stream: `reasoning` and `text` events carry `{"text":
//! "..."}` fragments, then a `done` event ends a complete answer, or an `error` event, `{"error":
//! "..."}`, ends one that broke off.

use std::{convert::Infallible, sync::Arc};

use axum::{
    Json, Router,
    extract::{FromRequestParts, State, rejection::JsonRejection},
    http::{HeaderValue, StatusCode, header, request::Parts},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::post,
};
use axum_extra::{
    TypedHeader,
    headers::{Authorization, authorization::Bearer},
    typed_header::TypedHeaderRejection,
};
use futures::{StreamExt, stream};
use serde::Deserialize;
use serde_json::json;
use sietch_agents::{AgentError, Answer, AnswerEvent};
use sietch_auth::{Auth, AuthError, Credential};
use sietch_common::{AgentId, error_chain};
use sietch_daemon::{Daemon, DaemonError};
use tokio::sync::mpsc;

/// How many answer events wait for a slow client before the turn waits for it.
const ANSWER_BUFFER: usize = 32;

#[derive(Debug, Clone)]
struct AppState {
    auth: Arc<dyn Auth>,
    daemon: Daemon,
}

/// The HTTP API over `daemon`, authenticating callers with `auth`.
pub fn router(auth: Arc<dyn Auth>, daemon: Daemon) -> Router {
    Router::new()
        .route("/query", post(query))
        .with_state(AppState { auth, daemon })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct QueryBody {
    agent: AgentId,
    query: String,
}

/// Proof that the caller presented a credential the API's [`Auth`] accepted. Only the extractor
/// builds one, so a handler that takes it cannot run for an unauthenticated caller. Being a
/// [`FromRequestParts`] extractor, it runs before any body extractor.
#[derive(Debug)]
struct Authenticated(());

impl FromRequestParts<AppState> for Authenticated {
    type Rejection = Unauthenticated;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let TypedHeader(Authorization(bearer)) =
            TypedHeader::<Authorization<Bearer>>::from_request_parts(parts, state)
                .await
                .map_err(Unauthenticated::NoBearerToken)?;
        state
            .auth
            .authenticate(&Credential::bearer(bearer.token()))
            .map_err(Unauthenticated::Refused)?;
        Ok(Self(()))
    }
}

/// Why a caller was not authenticated. Every variant answers the same 401, so the response does
/// not tell a caller which part was wrong.
#[derive(Debug, thiserror::Error)]
enum Unauthenticated {
    /// No `Authorization: Bearer <token>` header, or one that does not parse.
    #[error("no bearer token")]
    NoBearerToken(#[source] TypedHeaderRejection),
    /// The token was refused.
    #[error("the credential was refused")]
    Refused(#[source] AuthError),
}

impl IntoResponse for Unauthenticated {
    fn into_response(self) -> Response {
        tracing::debug!(reason = %error_chain(&self), "refusing an unauthenticated call");
        let mut response = (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error": "unauthenticated"})),
        )
            .into_response();
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        response
    }
}

async fn query(
    _: Authenticated,
    State(state): State<AppState>,
    body: Result<Json<QueryBody>, JsonRejection>,
) -> Response {
    let body = match body {
        Ok(Json(body)) => body,
        Err(rejection) => return failure(rejection.status(), &rejection),
    };
    match state.daemon.query(body.agent, body.query).await {
        Ok(answer) => {
            let (client, events) = mpsc::channel(ANSWER_BUFFER);
            // Detached on purpose: the turn outlives the request, so an answer whose client left
            // is still read to its end and recorded. Its errors are logged and recorded inside.
            tokio::spawn(relay(answer, client));
            let events = stream::unfold(events, |mut events| async move {
                events
                    .recv()
                    .await
                    .map(|event| (Ok::<_, Infallible>(event), events))
            });
            Sse::new(events)
                .keep_alive(KeepAlive::default())
                .into_response()
        }
        Err(error) => {
            if matches!(error, DaemonError::Agent(_)) {
                tracing::error!(error = %error_chain(&error), "could not start the query");
            }
            failure(status(&error), &error)
        }
    }
}

/// The HTTP status a refused query answers with.
const fn status(error: &DaemonError) -> StatusCode {
    match error {
        DaemonError::NotServed(_) => StatusCode::NOT_FOUND,
        DaemonError::InvalidQuery(_) => StatusCode::BAD_REQUEST,
        DaemonError::Agent(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

/// Read `answer` to its end, so it is recorded, forwarding each event to `client` while it
/// listens.
async fn relay(mut answer: Answer, client: mpsc::Sender<Event>) {
    let mut listening = true;
    while let Some(item) = answer.next().await {
        let event = event(item);
        if listening && client.send(event).await.is_err() {
            listening = false;
            tracing::debug!("the client left; finishing the answer so it is recorded");
        }
    }
}

fn failure(status: StatusCode, error: &dyn std::error::Error) -> Response {
    (status, Json(json!({"error": error.to_string()}))).into_response()
}

fn event(item: Result<AnswerEvent, AgentError>) -> Event {
    match item {
        Ok(AnswerEvent::Text(text)) => Event::default().event("text").data(fragment(&text)),
        Ok(AnswerEvent::Reasoning(text)) => {
            Event::default().event("reasoning").data(fragment(&text))
        }
        Ok(AnswerEvent::Done) => Event::default().event("done").data("{}"),
        Err(error) => {
            let reason = error_chain(&error);
            tracing::error!(error = %reason, "the answer broke off");
            Event::default()
                .event("error")
                .data(json!({"error": reason}).to_string())
        }
    }
}

fn fragment(text: &str) -> String {
    json!({"text": text}).to_string()
}
