//! HTTP: serves the routes services deliver, on one listener, to the callers the authentication
//! accepts and to no one else.

use std::{
    any::Any,
    collections::BTreeMap,
    convert::Infallible,
    net::SocketAddr,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
    task::{Context, Poll},
};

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
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use tower::{ServiceExt as _, util::Oneshot};

use crate::Transport;

/// The HTTP transport: one listener for every service that chose it. Everything it serves sits
/// behind its authentication, except the paths the daemon declared [public](Http::public).
#[derive(Debug, Clone)]
pub struct Http {
    listen: SocketAddr,
    auth: Arc<dyn Auth>,
    public: Vec<String>,
    routes: Routes,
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
        let routes = Routes::new(Arc::new(Gate {
            auth: Arc::clone(&auth),
            public: Vec::new(),
        }));
        Self {
            listen,
            auth,
            public: Vec::new(),
            routes,
        }
    }

    /// The handle that mounts the services' routes on this transport, and unmounts them, while it
    /// serves.
    #[must_use]
    pub fn routes(&self) -> Routes {
        self.routes.clone()
    }

    /// What this transport serves: each request goes to the routes mounted when it arrives. A
    /// request already under way keeps the routes it arrived to, so unmounting does not cut it.
    pub fn dispatcher(&self) -> Router {
        Router::new().fallback_service(Dispatch(self.routes.table.subscribe()))
    }

    /// Listen and serve the [mounted](Routes::mount) routes until `cancel` fires.
    ///
    /// # Errors
    /// [`HttpError`] when the address cannot be listened on, or the server fails.
    pub async fn listen(self, cancel: CancellationToken) -> Result<(), HttpError> {
        let listener = tokio::net::TcpListener::bind(self.listen)
            .await
            .map_err(|source| HttpError::Listen {
                listen: self.listen,
                source,
            })?;
        tracing::info!(listen = %self.listen, "serving HTTP");
        axum::serve(listener, self.dispatcher())
            .with_graceful_shutdown(cancel.cancelled_owned())
            .await
            .map_err(HttpError::Serve)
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

/// What a service hands the HTTP transport: the routes only an authenticated caller reaches, and
/// the ones any caller reaches. Being public is said here, in the type, route by route.
#[derive(Debug, Default)]
pub struct HttpRoutes {
    protected: Router,
    public: Router,
}

impl HttpRoutes {
    /// `router`, reached only by a caller the authentication accepts.
    #[must_use]
    pub fn protected(router: Router) -> Self {
        Self {
            protected: router,
            public: Router::new(),
        }
    }

    /// `router`, reached by any caller, without a token.
    #[must_use]
    pub fn public(router: Router) -> Self {
        Self {
            protected: Router::new(),
            public: router,
        }
    }

    /// These routes, with `router` as the ones any caller reaches.
    #[must_use]
    pub fn with_public(mut self, router: Router) -> Self {
        self.public = router;
        self
    }

    /// The routes as one router, the protected ones behind `gate`. Panics when the protected and
    /// the public routes overlap; see [`guarded`].
    fn into_router(self, gate: &Arc<Gate>) -> Router {
        // axum refuses a route layer on a router without routes.
        let protected = if self.protected.has_routes() {
            self.protected.route_layer(middleware::from_fn_with_state(
                Arc::clone(gate),
                authenticate,
            ))
        } else {
            self.protected
        };
        protected.merge(self.public)
    }
}

/// The handle that mounts routes on the HTTP transport while it serves.
#[derive(Debug, Clone)]
pub struct Routes {
    table: Arc<watch::Sender<Table>>,
}

impl Routes {
    fn new(gate: Arc<Gate>) -> Self {
        let router = joined(&gate, &BTreeMap::new());
        Self {
            table: Arc::new(watch::Sender::new(Table {
                gate,
                next: 0,
                mounts: BTreeMap::new(),
                router,
            })),
        }
    }

    /// Mount `routes`: the next request reaches them, and they stay mounted while the returned
    /// [`Mounted`] lives.
    ///
    /// # Errors
    /// [`MountError::Overlaps`] when one of the routes is already mounted, or is both protected
    /// and public; nothing is mounted then.
    pub fn mount(&self, routes: HttpRoutes) -> Result<Mounted, MountError> {
        // Replaced inside: `send_if_modified` always runs its closure.
        let mut outcome = Err(MountError::Overlaps(String::new()));
        self.table.send_if_modified(|table| {
            let id = table.next;
            let mut mounts = table.mounts.clone();
            let gate = Arc::clone(&table.gate);
            outcome = guarded(|| {
                mounts.insert(id, routes.into_router(&gate));
                joined(&gate, &mounts)
            })
            .map(|router| {
                table.next += 1;
                table.mounts = mounts;
                table.router = router;
                id
            });
            outcome.is_ok()
        });
        outcome.map(|id| Mounted {
            id,
            table: Arc::clone(&self.table),
        })
    }
}

/// Routes mounted on the HTTP transport. Dropping it unmounts them: the next request no longer
/// reaches them, while a response already under way, such as an event stream, goes on.
#[derive(Debug)]
#[must_use = "dropping it unmounts the routes at once"]
pub struct Mounted {
    id: u64,
    table: Arc<watch::Sender<Table>>,
}

impl Drop for Mounted {
    fn drop(&mut self) {
        self.table.send_modify(|table| {
            table.mounts.remove(&self.id);
            match guarded(|| joined(&table.gate, &table.mounts)) {
                Ok(router) => table.router = router,
                // What is left was joined before without overlapping, so this does not happen.
                Err(error) => {
                    tracing::error!(%error, "could not rejoin the routes after unmounting");
                }
            }
        });
    }
}

/// Why routes could not be mounted.
#[derive(Debug, thiserror::Error)]
pub enum MountError {
    /// A route is mounted already, or declared both protected and public.
    #[error("the routes overlap: {0}")]
    Overlaps(String),
}

/// The routes mounted on the transport, and the router they make together.
#[derive(Debug)]
struct Table {
    gate: Arc<Gate>,
    next: u64,
    mounts: BTreeMap<u64, Router>,
    router: Router,
}

/// The `mounts` together. A path no route answers is refused to a caller without a token, like a
/// protected one, so a caller cannot tell which paths exist; with a token it is not found. Panics
/// when two mounts overlap; see [`guarded`].
fn joined(gate: &Arc<Gate>, mounts: &BTreeMap<u64, Router>) -> Router {
    let unmatched = Router::new()
        .fallback(|| async { StatusCode::NOT_FOUND })
        .layer(middleware::from_fn_with_state(
            Arc::clone(gate),
            authenticate,
        ));
    mounts.values().cloned().fold(unmatched, Router::merge)
}

/// Run `join`, turning its panic into an error: axum reports overlapping routes only by
/// panicking, and a service that mounts a taken route must be refused, not take the daemon down.
fn guarded<T>(join: impl FnOnce() -> T) -> Result<T, MountError> {
    catch_unwind(AssertUnwindSafe(join))
        .map_err(|panic| MountError::Overlaps(panic_message(panic.as_ref())))
}

/// The text a panic carried, when it carried one.
fn panic_message(panic: &(dyn Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|message| (*message).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "no message".to_owned())
}

/// Sends each request to the router of the routes mounted when it arrives.
#[derive(Clone)]
struct Dispatch(watch::Receiver<Table>);

impl tower::Service<Request> for Dispatch {
    type Response = Response;
    type Error = Infallible;
    type Future = Oneshot<Router, Request>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, request: Request) -> Self::Future {
        // The borrow is let go before the request runs, so a mount never waits for one.
        let router = self.0.borrow().router.clone();
        router.oneshot(request)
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
