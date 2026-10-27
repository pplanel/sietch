//! HTTP: serves a `tower::Service` to the callers the authentication accepts, and to no one else.

use std::{convert::Infallible, future::Future, sync::Arc};

use axum::{
    Json, Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use axum_extra::{
    TypedHeader,
    headers::{Authorization, authorization::Bearer},
    typed_header::TypedHeaderRejection,
};
use serde_json::json;
use sietch_auth::{Auth, AuthError, Credential};
use sietch_common::error_chain;
use tower::Service;

/// The HTTP transport. Everything it serves sits behind its authentication.
#[derive(Debug, Clone)]
pub struct Http {
    auth: Arc<dyn Auth>,
}

/// Why the HTTP transport stopped serving.
#[derive(Debug, thiserror::Error)]
pub enum HttpError {
    /// The server failed while serving.
    #[error("the HTTP server failed")]
    Serve(#[source] std::io::Error),
}

impl Http {
    /// The transport, letting through only the callers `auth` accepts.
    #[must_use]
    pub fn new(auth: Arc<dyn Auth>) -> Self {
        Self { auth }
    }

    /// `service` behind the authentication: a caller without a bearer token `auth` accepts gets
    /// a 401 and never reaches it.
    pub fn router<S>(&self, service: S) -> Router
    where
        S: Service<Request<Body>, Response = Response, Error = Infallible>
            + Clone
            + Send
            + Sync
            + 'static,
        S::Future: Send + 'static,
    {
        Router::new()
            .fallback_service(service)
            .layer(middleware::from_fn_with_state(
                Arc::clone(&self.auth),
                authenticate,
            ))
    }

    /// Serve `service`, behind the authentication, on `listener` until `shutdown` resolves.
    ///
    /// # Errors
    /// [`HttpError::Serve`] when the server fails.
    pub async fn serve<S>(
        &self,
        listener: tokio::net::TcpListener,
        service: S,
        shutdown: impl Future<Output = ()> + Send + 'static,
    ) -> Result<(), HttpError>
    where
        S: Service<Request<Body>, Response = Response, Error = Infallible>
            + Clone
            + Send
            + Sync
            + 'static,
        S::Future: Send + 'static,
    {
        axum::serve(listener, self.router(service))
            .with_graceful_shutdown(shutdown)
            .await
            .map_err(HttpError::Serve)
    }
}

/// Let the request through only when it carries a bearer token `auth` accepts.
async fn authenticate(
    State(auth): State<Arc<dyn Auth>>,
    bearer: Result<TypedHeader<Authorization<Bearer>>, TypedHeaderRejection>,
    request: Request,
    next: Next,
) -> Response {
    let TypedHeader(Authorization(bearer)) = match bearer {
        Ok(bearer) => bearer,
        Err(rejection) => return Unauthenticated::NoBearerToken(rejection).into_response(),
    };
    match auth.authenticate(&Credential::bearer(bearer.token())) {
        Ok(()) => next.run(request).await,
        Err(error) => Unauthenticated::Refused(error).into_response(),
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
