//! HTTP: serves the routes services deliver, on one listener, to the callers the authentication
//! accepts and to no one else.

use std::{net::SocketAddr, sync::Arc};

use axum::{
    Json, Router,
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
use tokio_util::sync::CancellationToken;

use crate::Transport;

/// The HTTP transport: one listener for every service that chose it. Everything it serves sits
/// behind its authentication, except the paths the daemon declared [public](Http::public).
#[derive(Debug, Clone)]
pub struct Http {
    listen: SocketAddr,
    auth: Arc<dyn Auth>,
    public: Vec<String>,
}

/// What the authentication decides from: who it accepts and which paths it does not ask about.
#[derive(Debug)]
struct Gate {
    auth: Arc<dyn Auth>,
    public: Vec<String>,
}

impl Gate {
    /// Whether `path` is one of the public paths or sits under one, whole segments only: `/docs`
    /// opens `/docs` and `/docs/ui.css`, not `/docs-old`.
    fn is_public(&self, path: &str) -> bool {
        self.public.iter().any(|public| {
            path.strip_prefix(public.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    }
}

/// Why the HTTP transport stopped serving.
#[derive(Debug, thiserror::Error)]
pub enum HttpError {
    /// The address could not be listened on.
    #[error("could not listen on {listen}")]
    Listen {
        /// The address.
        listen: SocketAddr,
        /// The cause.
        #[source]
        source: std::io::Error,
    },
    /// The server failed while serving.
    #[error("the HTTP server failed")]
    Serve(#[source] std::io::Error),
}

impl Http {
    /// The transport listening on `listen`, letting through only the callers `auth` accepts.
    #[must_use]
    pub fn new(listen: SocketAddr, auth: Arc<dyn Auth>) -> Self {
        Self {
            listen,
            auth,
            public: Vec::new(),
        }
    }

    /// Serve `path`, and everything under it, to callers without a token. `path` starts with `/`
    /// and has no trailing `/`; it matches whole segments, so `/docs` does not open `/docs-old`.
    #[must_use]
    pub fn public(mut self, path: impl Into<String>) -> Self {
        self.public.push(path.into());
        self
    }

    /// The `endpoints` together, behind the authentication: a caller without a bearer token
    /// `auth` accepts gets a 401 and never reaches them, unless the path is [public](Self::public).
    /// Two endpoints must not declare the same route.
    pub fn router(&self, endpoints: Vec<Router>) -> Router {
        let gate = Arc::new(Gate {
            auth: Arc::clone(&self.auth),
            public: self.public.clone(),
        });
        endpoints
            .into_iter()
            .fold(Router::new(), Router::merge)
            .layer(middleware::from_fn_with_state(gate, authenticate))
    }
}

impl Transport for Http {
    type Endpoint = Router;
    type Error = HttpError;

    fn name(&self) -> &'static str {
        "http"
    }

    async fn serve(
        self,
        endpoints: Vec<Router>,
        cancel: CancellationToken,
    ) -> Result<(), HttpError> {
        let listener = tokio::net::TcpListener::bind(self.listen)
            .await
            .map_err(|source| HttpError::Listen {
                listen: self.listen,
                source,
            })?;
        tracing::info!(listen = %self.listen, "serving HTTP");
        axum::serve(listener, self.router(endpoints))
            .with_graceful_shutdown(cancel.cancelled_owned())
            .await
            .map_err(HttpError::Serve)
    }
}

/// Let the request through when its path is public, or when it carries a bearer token the
/// gate's `auth` accepts.
async fn authenticate(
    State(gate): State<Arc<Gate>>,
    bearer: Result<TypedHeader<Authorization<Bearer>>, TypedHeaderRejection>,
    request: Request,
    next: Next,
) -> Response {
    if gate.is_public(request.uri().path()) {
        return next.run(request).await;
    }
    let TypedHeader(Authorization(bearer)) = match bearer {
        Ok(bearer) => bearer,
        Err(rejection) => return Unauthenticated::NoBearerToken(rejection).into_response(),
    };
    match gate.auth.authenticate(&Credential::bearer(bearer.token())) {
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
