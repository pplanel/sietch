//! The Health service: the aggregate health of the registered services, at `GET /health` over
//! HTTP. It answers 200 while nothing is down and 503 otherwise, with each service's status:
//! `{"status": "degraded", "services": [{"name": "a", "status": "degraded", "reason": "..."}]}`.

use std::net::SocketAddr;

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use futures::future::{self, BoxFuture, FutureExt as _};
use serde::Serialize;
use sietch_transport::{Http, HttpError};

use crate::{Health, HealthReport, HealthView, Service, ServiceError, Shutdown, Status};

/// Serves the registry's health over HTTP.
#[derive(Debug)]
pub struct HealthService {
    listen: SocketAddr,
    http: Http,
    health: HealthView,
}

/// Why the Health service stopped.
#[derive(Debug, thiserror::Error)]
enum HealthServiceError {
    /// The address could not be listened on.
    #[error("could not listen on {listen}")]
    Listen {
        listen: SocketAddr,
        #[source]
        source: std::io::Error,
    },
    /// The HTTP transport failed.
    #[error(transparent)]
    Http(#[from] HttpError),
}

impl HealthService {
    /// The service, showing `health` on `listen` through `http`.
    #[must_use]
    pub const fn new(listen: SocketAddr, http: Http, health: HealthView) -> Self {
        Self {
            listen,
            http,
            health,
        }
    }

    /// What the service serves, before any transport.
    pub fn routes(&self) -> Router {
        Router::new()
            .route("/health", get(show))
            .with_state(self.health.clone())
    }

    async fn serve(&self, shutdown: Shutdown) -> Result<(), HealthServiceError> {
        let listener = tokio::net::TcpListener::bind(self.listen)
            .await
            .map_err(|source| HealthServiceError::Listen {
                listen: self.listen,
                source,
            })?;
        tracing::info!(listen = %self.listen, "serving health");
        self.http
            .serve(listener, self.routes(), shutdown.requested())
            .await?;
        Ok(())
    }
}

impl Service for HealthService {
    fn name(&self) -> &'static str {
        "health"
    }

    fn run(&self, shutdown: Shutdown) -> BoxFuture<'_, Result<(), ServiceError>> {
        self.serve(shutdown)
            .map(|served| served.map_err(ServiceError::new))
            .boxed()
    }

    fn health(&self) -> BoxFuture<'_, Health> {
        future::ready(Health::up()).boxed()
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
