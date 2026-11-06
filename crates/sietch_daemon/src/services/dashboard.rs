//! The Dashboard service: one page where Pedro sees the daemon and talks to it.
//!
//! Over HTTP, `GET /dashboard` is a single HTML page, embedded in the binary: no dependency and no
//! script from elsewhere. It is served without the bearer token
//! ([`DashboardService::PUBLIC_PATHS`]), because a browser cannot send a header when it opens a
//! page. The page asks for the token, keeps it for the tab only, and sends it on every call it
//! makes to the other services, so it shows and does nothing that the token would not allow.
//!
//! `GET /state` is the runtime state, serialized, for the page's State tab. It sits outside
//! `/dashboard` on purpose: a public path opens everything under it, so the state stays behind the
//! bearer token.

use axum::{Json, Router, http::header, response::Html, routing::get};
use sietch_state::State;
use sietch_transport::Http;

use crate::Service;

/// The page, with its style and script.
const PAGE: &str = include_str!("dashboard/index.html");

/// What the page may load and call: itself, and the daemon it came from.
const POLICY: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
                      connect-src 'self'; img-src data:; media-src data:; base-uri 'none'; form-action 'none'; \
                      frame-ancestors 'none'";

/// Serves the dashboard page and the serialized runtime state it shows.
#[derive(Debug, Clone)]
pub struct DashboardService {
    state: State,
}

impl DashboardService {
    /// The paths this service serves without the bearer token, for the daemon to declare public
    /// on the HTTP transport. A public path opens everything under it, so no route of any service
    /// may sit under `/dashboard`.
    pub const PUBLIC_PATHS: [&'static str; 1] = ["/dashboard"];

    /// The service, showing `state`.
    #[must_use]
    pub const fn new(state: State) -> Self {
        Self { state }
    }
}

impl Service for DashboardService {
    type Transport = Http;

    fn name(&self) -> &'static str {
        "dashboard"
    }

    fn endpoint(&self) -> Router {
        let state = self.state.clone();
        Router::new()
            .route(
                "/dashboard",
                get(|| async { ([(header::CONTENT_SECURITY_POLICY, POLICY)], Html(PAGE)) }),
            )
            .route(
                "/state",
                get(move || {
                    let state = state.clone();
                    async move { Json(state.snapshot().view()) }
                }),
            )
    }
}
