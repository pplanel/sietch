//! The HTTP API for clients.
//!
//! `POST /query` with `Authorization: Bearer <token>` and a body `{"query": "..."}` answers as a
//! server-sent event stream: `reasoning` and `text` events carry `{"text": "..."}` fragments, then
//! a `done` event ends a complete answer, or an `error` event, `{"error": "..."}`, ends one that
//! broke off.

use std::{convert::Infallible, sync::Arc};

use axum::{
    Json, Router,
    extract::{FromRequestParts, State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts},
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
use sietch_auth::{Auth, AuthError, Credential};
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

/// Proof that the caller presented a credential the API's [`Auth`] accepted. Only the extractor
/// builds one, so a handler that takes it cannot run for an unauthenticated caller. Being a
/// [`FromRequestParts`] extractor, it runs before any body extractor.
#[derive(Debug)]
struct Authenticated(());

impl FromRequestParts<AppState> for Authenticated {
    type Rejection = Unauthenticated;

    fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        // `Auth` is synchronous, so the decision is made now and the future is already ready.
        std::future::ready(Self::check(&parts.headers, state.auth.as_ref()))
    }
}

impl Authenticated {
    fn check(headers: &HeaderMap, auth: &dyn Auth) -> Result<Self, Unauthenticated> {
        let credential = bearer(headers).ok_or(Unauthenticated::MissingCredential)?;
        auth.authenticate(&credential)
            .map_err(Unauthenticated::Refused)?;
        Ok(Self(()))
    }
}

/// Why a caller was not authenticated. Every variant answers the same 401, so the response does
/// not tell a caller which part was wrong.
#[derive(Debug, thiserror::Error)]
enum Unauthenticated {
    /// No `Authorization: Bearer <token>` header.
    #[error("no bearer token")]
    MissingCredential,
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
