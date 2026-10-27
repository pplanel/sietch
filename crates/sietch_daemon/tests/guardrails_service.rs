//! The Guardrails service through the HTTP transport's router and its sync: the base changes
//! without a restart, and a project rule applies, only to its project, once Pedro approves it.

use std::{net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sietch_approvals::{ApprovalId, Approvals, InMemoryNotifier};
use sietch_auth::InMemoryAuth;
use sietch_common::{FixedClock, Timestamp};
use sietch_daemon::{GuardrailsService, Service as _};
use sietch_guardrails::{Action, Base, Decision, Replica};
use sietch_state::State;
use sietch_transport::Http;
use tower::ServiceExt as _;

struct World {
    service: GuardrailsService,
    approvals: Approvals,
    replica: Replica,
    router: Router,
}

async fn world() -> anyhow::Result<World> {
    let state = State::start();
    let approvals = Approvals::new(
        state.clone(),
        Arc::new(InMemoryNotifier::default()),
        Arc::new(FixedClock::at(Timestamp::from_unix_millis(0))),
        Duration::from_secs(60),
    );
    let replica = Replica::default();
    let service = GuardrailsService::new(state, approvals.clone(), replica.clone());
    service.seed(&Base::default()).await?;
    service.sync().await?;
    let router = Http::new(
        SocketAddr::from(([127, 0, 0, 1], 0)),
        Arc::new(InMemoryAuth::accepting_all()),
    )
    .router(vec![service.endpoint()]);
    Ok(World {
        service,
        approvals,
        replica,
        router,
    })
}

async fn send(
    router: &Router,
    method: &str,
    path: &str,
    body: &Value,
) -> anyhow::Result<(StatusCode, Value)> {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, "Bearer any")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))?;
    let response = router.clone().oneshot(request).await?;
    let status = response.status();
    let bytes = response.into_body().collect().await?.to_bytes();
    Ok((
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    ))
}

fn write(path: &str) -> Action {
    Action::Write {
        path: PathBuf::from(path),
    }
}

#[tokio::test]
async fn a_change_to_the_base_takes_effect_without_a_restart() -> anyhow::Result<()> {
    let world = world().await?;
    assert!(matches!(
        world.replica.current().decide(&write("/w/a")),
        Decision::Ask(_)
    ));

    let (status, _) = send(
        &world.router,
        "PUT",
        "/guardrails",
        &json!({"rules": [{"effect": "allow", "under": "/w"}]}),
    )
    .await?;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        world.replica.current().decide(&write("/w/a")),
        Decision::Allow
    );
    let (_, shown) = send(&world.router, "GET", "/guardrails", &Value::Null).await?;
    assert_eq!(shown["rules"][0]["effect"], "allow");
    Ok(())
}

#[tokio::test]
async fn a_project_rule_applies_to_its_project_only_after_pedro_says_yes() -> anyhow::Result<()> {
    let world = world().await?;
    let (status, body) = send(
        &world.router,
        "POST",
        "/guardrails/projects",
        &json!({"project": "/w/notes", "rule": {"effect": "allow"}}),
    )
    .await?;
    assert_eq!(status, StatusCode::ACCEPTED);
    world.service.sync().await?;
    assert!(matches!(
        world.replica.current().decide(&write("/w/notes/a")),
        Decision::Ask(_)
    ));

    let id = ApprovalId::parse(body["approval"].as_str().unwrap_or_default())?;
    world.approvals.answer(id, true, None).await?;
    world.service.sync().await?;

    assert_eq!(
        world.replica.current().decide(&write("/w/notes/a")),
        Decision::Allow
    );
    assert!(matches!(
        world.replica.current().decide(&write("/w/other/a")),
        Decision::Ask(_)
    ));
    assert_eq!(world.replica.current().projects().len(), 1);
    Ok(())
}

#[tokio::test]
async fn a_refused_proposal_is_dropped() -> anyhow::Result<()> {
    let world = world().await?;
    let (_, body) = send(
        &world.router,
        "POST",
        "/guardrails/projects",
        &json!({"project": "/w/notes", "rule": {"effect": "allow"}}),
    )
    .await?;
    let id = ApprovalId::parse(body["approval"].as_str().unwrap_or_default())?;
    world
        .approvals
        .answer(id, false, Some("too broad".into()))
        .await?;
    world.service.sync().await?;
    world.service.sync().await?;
    assert_eq!(world.replica.current().projects().len(), 0);
    let (status, _) = send(
        &world.router,
        "POST",
        "/guardrails/projects",
        &json!({"project": "relative", "rule": {"effect": "allow"}}),
    )
    .await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    Ok(())
}
