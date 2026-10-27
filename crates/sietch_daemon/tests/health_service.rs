//! The Health service, driven through the HTTP transport's router: `/health` shows the aggregate
//! of the registered services.

use std::{sync::Arc, time::Duration};

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
    response::Response,
};
use futures::future::{self, BoxFuture, FutureExt as _};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sietch_auth::InMemoryAuth;
use sietch_daemon::{
    Health, HealthPolicy, HealthService, HealthView, Registry, Service, ServiceError, Shutdown,
};
use sietch_transport::Http;
use tower::ServiceExt as _;

const POLICY: HealthPolicy = HealthPolicy {
    interval: Duration::from_secs(1),
    timeout: Duration::from_millis(100),
};

/// A service that runs until shutdown and always answers `health`.
#[derive(Debug)]
struct Fixed {
    name: &'static str,
    health: Health,
}

impl Service for Fixed {
    fn name(&self) -> &'static str {
        self.name
    }

    fn run(&self, shutdown: Shutdown) -> BoxFuture<'_, Result<(), ServiceError>> {
        shutdown.requested().map(Ok).boxed()
    }

    fn health(&self) -> BoxFuture<'_, Health> {
        future::ready(self.health.clone()).boxed()
    }
}

/// Run a registry of `services` long enough for one round of checks, and return its health.
async fn checked(services: Vec<Fixed>) -> HealthView {
    let mut registry = Registry::new(POLICY);
    for service in services {
        registry.register(service);
    }
    let health = registry.health();
    tokio::spawn(registry.run(future::pending()));
    tokio::time::sleep(POLICY.interval).await;
    health
}

async fn get_health(view: HealthView) -> anyhow::Result<(StatusCode, Value)> {
    let service = HealthService::new("127.0.0.1:0".parse()?, accepting_all(), view);
    let response: Response = accepting_all()
        .router(service.routes())
        .oneshot(
            Request::get("/health")
                .header(header::AUTHORIZATION, "Bearer any")
                .body(Body::empty())?,
        )
        .await?;
    let status = response.status();
    let bytes = response.into_body().collect().await?.to_bytes();
    Ok((status, serde_json::from_slice(&bytes)?))
}

fn accepting_all() -> Http {
    Http::new(Arc::new(InMemoryAuth::accepting_all()))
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
    .await;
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
    .await;
    let (status, body) = get_health(view).await?;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        body,
        json!({
            "status": "down",
            "services": [{"name": "a", "status": "down", "reason": "no disk"}],
        })
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn the_health_service_itself_is_up() -> anyhow::Result<()> {
    let service = HealthService::new(
        "127.0.0.1:0".parse()?,
        accepting_all(),
        Registry::new(POLICY).health(),
    );
    assert_eq!(service.health().await, Health::up());
    Ok(())
}
