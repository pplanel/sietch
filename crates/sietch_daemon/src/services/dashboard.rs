//! The Dashboard service: one page where Pedro sees the daemon and talks to it.
//!
//! Over HTTP, `GET /dashboard` is a single HTML page, embedded in the binary: no dependency and no
//! script from elsewhere. It is a public route, served without the bearer token, because a
//! browser cannot send a header when it opens a page. The page asks for the token, keeps it for
//! the tab only, and sends it on every call it makes to the other services, so it shows and does
//! nothing that the token would not allow.
//!
//! `GET /state` is the runtime state, serialized, for the page's State tab: a protected route,
//! behind the bearer token.

use axum::{Json, Router, http::header, response::Html, routing::get};
use sietch_state::State;
use sietch_transport::HttpRoutes;

use crate::{HttpService, Service, ServiceSpec};

/// The page, with its style and script.
const PAGE: &str = include_str!("dashboard/index.html");

/// What the page may load and call: itself, and the daemon it came from.
const POLICY: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
                      connect-src 'self'; img-src data:; base-uri 'none'; form-action 'none'; \
                      frame-ancestors 'none'";

/// Serves the dashboard page and the serialized runtime state it shows.
#[derive(Debug, Clone)]
pub struct DashboardService {
    state: State,
}

impl DashboardService {
    /// The service, showing `state`.
    #[must_use]
    pub const fn new(state: State) -> Self {
        Self { state }
    }
}

impl Service for DashboardService {
    type Spec = ServiceSpec;

    fn name(&self) -> &'static str {
        "dashboard"
    }
}

impl HttpService for DashboardService {
    fn routes(&self) -> HttpRoutes {
        let state = self.state.clone();
        let page = Router::new().route(
            "/dashboard",
            get(|| async { ([(header::CONTENT_SECURITY_POLICY, POLICY)], Html(PAGE)) }),
        );
        let snapshot = Router::new().route(
            "/state",
            get(move || {
                let state = state.clone();
                async move { Json(state.snapshot().view()) }
            }),
        );
        HttpRoutes::protected(snapshot).with_public(page)
    }
}
