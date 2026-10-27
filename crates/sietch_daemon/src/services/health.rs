//! The Health service: the aggregate health of the registered services, at `GET /health` over
//! HTTP. It answers 200 while nothing is down and 503 otherwise, with each service's status:
//! `{"status": "degraded", "services": [{"name": "a", "status": "degraded", "reason": "..."}]}`.

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;
use sietch_transport::Http;

use crate::{HealthReport, HealthView, Service, Status};

/// Serves the registry's health over HTTP.
#[derive(Debug)]
pub struct HealthService {
    health: HealthView,
}

impl HealthService {
    /// The service, showing `health`.
    #[must_use]
    pub const fn new(health: HealthView) -> Self {
        Self { health }
    }
}

impl Service for HealthService {
    type Transport = Http;

    fn name(&self) -> &'static str {
        "health"
    }

    fn endpoint(&self) -> Router {
        Router::new()
            .route("/health", get(show))
            .with_state(self.health.clone())
    }
}

#[derive(Serialize)]
struct ReportBody {
    status: StatusName,
    services: Vec<ServiceBody>,
}

#[derive(Serialize)]
struct ServiceBody {
    name: &'static str,
    status: StatusName,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum StatusName {
    Up,
    Degraded,
    Down,
}

impl From<Status> for StatusName {
    fn from(status: Status) -> Self {
        match status {
            Status::Up => Self::Up,
            Status::Degraded => Self::Degraded,
            Status::Down => Self::Down,
        }
    }
}

impl From<&HealthReport> for ReportBody {
    fn from(report: &HealthReport) -> Self {
        Self {
            status: report.status().into(),
            services: report
                .services()
                .iter()
                .map(|service| ServiceBody {
                    name: service.name(),
                    status: service.health().status().into(),
                    reason: service.health().reason().map(str::to_owned),
                })
                .collect(),
        }
    }
}

async fn show(State(health): State<HealthView>) -> Response {
    let report = health.current();
    let code = match report.status() {
        Status::Up | Status::Degraded => StatusCode::OK,
        Status::Down => StatusCode::SERVICE_UNAVAILABLE,
    };
    (code, Json(ReportBody::from(&report))).into_response()
}
