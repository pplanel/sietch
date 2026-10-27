//! The HTTP API for clients.
//!
//! `POST /query` with `Authorization: Bearer <token>` and a body `{"query": "..."}` answers as a
//! server-sent event stream: `reasoning` and `text` events carry `{"text": "..."}` fragments, then
//! a `done` event ends a complete answer, or an `error` event, `{"error": "..."}`, ends one that
//! broke off.

use std::{convert::Infallible, sync::Arc};

use axum::{
    Json, Router,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::post,
};
use futures::StreamExt;
use serde::Deserialize;
use serde_json::json;
use sietch_agents::{AgentError, AnswerEvent, FreeAgent, Query};
use sietch_auth::{Auth, Credential};
use sietch_common::error_chain;

#[derive(Debug, Clone)]
struct AppState {
    auth: Arc<dyn Auth>,
    agent: FreeAgent,
}

/// The API, authenticating callers with `auth` and answering queries with `agent`.
pub fn router(auth: Arc<dyn Auth>, agent: FreeAgent) -> Router {
    Router::new()
        .route("/query", post(query))
        .with_state(AppState { auth, agent })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct QueryBody {
    query: String,
}

async fn query(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Json<QueryBody>, JsonRejection>,
) -> Response {
    let authenticated =
        bearer(&headers).is_some_and(|credential| state.auth.authenticate(&credential).is_ok());
    if !authenticated {
        return unauthorized();
    }
    let query = match body {
        Ok(Json(body)) => match Query::parse(body.query) {
            Ok(query) => query,
            Err(error) => return failure(StatusCode::BAD_REQUEST, &error),
        },
        Err(rejection) => return failure(rejection.status(), &rejection),
    };
    match state.agent.query(query).await {
        Ok(answer) => Sse::new(answer.map(|item| Ok::<_, Infallible>(event(item))))
            .keep_alive(KeepAlive::default())
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error_chain(&error), "could not start the query");
            failure(StatusCode::INTERNAL_SERVER_ERROR, &error)
        }
    }
}

/// The bearer token in `headers`, if they carry one.
fn bearer(headers: &HeaderMap) -> Option<Credential> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let token = value.strip_prefix("Bearer ")?;
    Some(Credential::bearer(token))
}

fn unauthorized() -> Response {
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
