//! The HTTP API for clients.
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
use sietch_agents::{AgentError, Answer, AnswerEvent, FreeAgent, Query};
use sietch_auth::{Auth, AuthError, Credential};
use sietch_common::{AgentId, error_chain};
use tokio::sync::mpsc;

use crate::Served;

/// How many answer events wait for a slow client before the turn waits for it.
const ANSWER_BUFFER: usize = 32;

#[derive(Debug, Clone)]
struct AppState {
    auth: Arc<dyn Auth>,
    agent: FreeAgent,
    served: Served,
}

/// The API, authenticating callers with `auth` and answering queries to the `served` agents with
/// `agent`.
pub fn router(auth: Arc<dyn Auth>, agent: FreeAgent, served: Served) -> Router {
    Router::new()
        .route("/query", post(query))
        .with_state(AppState {
            auth,
            agent,
            served,
        })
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
    match state.agent.query(agent, query).await {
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
            tracing::error!(error = %error_chain(&error), "could not start the query");
            failure(StatusCode::INTERNAL_SERVER_ERROR, &error)
        }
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
