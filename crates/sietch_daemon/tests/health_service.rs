//! The Health service, driven through the HTTP transport's router: `/health` shows the aggregate
//! of the running services.

use std::{net::SocketAddr, sync::Arc, time::Duration};

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sietch_auth::InMemoryAuth;
use sietch_daemon::{
    Health, HealthService, HealthView, HttpService as _, Registry, Service, ServiceContext,
    ServiceError, ServiceKind, SupervisionPolicy, Supervisor,
};
use sietch_state::State;
use sietch_transport::Http;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt as _;

const POLICY: SupervisionPolicy = SupervisionPolicy {
    heartbeat: Duration::from_secs(1),
    stale_after: Duration::from_secs(3),
    ready_timeout: Duration::from_secs(10),
};

/// The fixed services' names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Name {
    A,
    B,
}

/// A service that is ready at once and always reports `health`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Fixed {
    name: Name,
    health: Health,
}

impl Service for Fixed {
    type Spec = Self;

    fn name(&self) -> &'static str {
        match self.name {
            Name::A => "a",
            Name::B => "b",
        }
    }

    async fn run(
        &self,
        cx: ServiceContext<Self>,
        cancel: CancellationToken,
    ) -> Result<(), ServiceError> {
        cx.reporter.ready();
        cx.reporter.report_until(&self.health, &cancel).await;
        Ok(())
    }
}

/// Supervise `services` long enough for a few health readings, and return their health.
async fn checked(services: Vec<Fixed>) -> anyhow::Result<HealthView> {
    let state = State::start();
    let registry = Registry::boot(
        |fixed: &Fixed| ServiceKind::internal(fixed.clone()),
        state.clone(),
        services,
    )
    .await?;
    let supervisor = Supervisor::new(POLICY, http());
    let health = supervisor.health();
    tokio::spawn(supervisor.run(registry, state, std::future::pending()));
    tokio::time::sleep(POLICY.heartbeat * 3).await;
    Ok(health)
}

fn http() -> Http {
    Http::new(
        SocketAddr::from(([127, 0, 0, 1], 0)),
        Arc::new(InMemoryAuth::accepting_all()),
    )
}

async fn get_health(view: HealthView) -> anyhow::Result<(StatusCode, Value)> {
    let http = http();
    let _mounted = http.routes().mount(HealthService::new(view).routes())?;
    let request = Request::get("/health")
        .header(header::AUTHORIZATION, "Bearer any")
        .body(Body::empty())?;
    let response = http.dispatcher().oneshot(request).await?;
    let status = response.status();
    let bytes = response.into_body().collect().await?.to_bytes();
    Ok((status, serde_json::from_slice(&bytes)?))
}

#[tokio::test(start_paused = true)]
async fn nothing_down_answers_ok_with_each_service() -> anyhow::Result<()> {
    let view = checked(vec![
        Fixed {
            name: Name::A,
            health: Health::up(),
        },
        Fixed {
            name: Name::B,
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
                {"name": "a#1", "status": "up"},
                {"name": "b#1", "status": "degraded", "reason": "slow disk"},
            ],
        })
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_service_down_answers_service_unavailable() -> anyhow::Result<()> {
    let view = checked(vec![Fixed {
        name: Name::A,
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
                {"name": "a#1", "status": "down", "reason": "no disk"},
            ],
        })
    );
    Ok(())
}
