//! The Health service, driven through the HTTP transport's router: `/health` shows the aggregate
//! of the registered services.

use std::{net::SocketAddr, sync::Arc, time::Duration};

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sietch_auth::InMemoryAuth;
use sietch_daemon::{
    Health, HealthService, HealthView, Registry, Service, ServiceError, SupervisionPolicy,
    Supervisor,
};
use sietch_transport::Http;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt as _;

const POLICY: SupervisionPolicy = SupervisionPolicy {
    heartbeat: Duration::from_secs(1),
    stale_after: Duration::from_secs(3),
    ready_timeout: Duration::from_secs(10),
};

/// A service that is ready at once and always reports `health`.
struct Fixed {
    name: &'static str,
    health: Health,
}

impl Service for Fixed {
    type Transport = ();

    fn name(&self) -> &'static str {
        self.name
    }

    fn endpoint(&self) {}

    async fn run(
        &self,
        supervisor: Supervisor,
        cancel: CancellationToken,
    ) -> Result<(), ServiceError> {
        supervisor.ready();
        supervisor.report_until(&self.health, &cancel).await;
        Ok(())
    }
}

/// Run a registry of `services` long enough for a few health readings, and return its health.
async fn checked(services: Vec<Fixed>) -> anyhow::Result<HealthView> {
    let mut registry = Registry::new(POLICY);
    for service in services {
        registry.register(service)?;
    }
    let health = registry.health();
    tokio::spawn(registry.run(std::future::pending()));
    tokio::time::sleep(POLICY.heartbeat * 3).await;
    Ok(health)
}

async fn get_health(view: HealthView) -> anyhow::Result<(StatusCode, Value)> {
    let http = Http::new(
        SocketAddr::from(([127, 0, 0, 1], 0)),
        Arc::new(InMemoryAuth::accepting_all()),
    );
    let request = Request::get("/health")
        .header(header::AUTHORIZATION, "Bearer any")
        .body(Body::empty())?;
    let response = http
        .router(vec![HealthService::new(view).endpoint()])
        .oneshot(request)
        .await?;
    let status = response.status();
    let bytes = response.into_body().collect().await?.to_bytes();
    Ok((status, serde_json::from_slice(&bytes)?))
}

#[tokio::test(start_paused = true)]
async fn nothing_down_answers_ok_with_each_service() -> anyhow::Result<()> {
    let view = checked(vec![
        Fixed {
            name: "a",
            health: Health::up(),
        },
        Fixed {
            name: "b",
            health: Health::degraded("slow disk"),
        },
    ])
    .await?;
    let (status, body) = get_health(view).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({
            "status": "degraded",
            "services": [
                {"name": "a", "status": "up"},
                {"name": "b", "status": "degraded", "reason": "slow disk"},
            ],
        })
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_service_down_answers_service_unavailable() -> anyhow::Result<()> {
    let view = checked(vec![Fixed {
        name: "a",
        health: Health::down("no disk"),
    }])
    .await?;
    let (status, body) = get_health(view).await?;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        body,
        json!({
            "status": "down",
            "services": [
                {"name": "a", "status": "down", "reason": "no disk"},
            ],
        })
    );
    Ok(())
}
