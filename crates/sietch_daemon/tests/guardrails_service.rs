//! The Guardrails service through the HTTP transport's router and its sync: the base changes
//! without a restart, and a project rule applies, only to its project, once Pedro approves it.

use std::{io, net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use futures::future::BoxFuture;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sietch_approvals::{ApprovalId, Approvals, InMemoryNotifier};
use sietch_auth::InMemoryAuth;
use sietch_common::{AgentId, FixedClock, Timestamp};
use sietch_daemon::{
    GuardrailsService, Health, Registry, Service, ServiceError, ServiceHealth, SupervisionPolicy,
    Supervisor,
};
use sietch_guardrails::{Action, Base, Decision, Replica};
use sietch_state::{Durable, DurableError, Expected, InMemoryDurable, Key, Loaded, State, Version};
use sietch_storage::StorageError;
use sietch_transport::Http;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt as _;

struct World {
    state: State,
    service: GuardrailsService,
    approvals: Approvals,
    replica: Replica,
    router: Router,
}

async fn world() -> anyhow::Result<World> {
    world_on(State::start()).await
}

async fn world_on(state: State) -> anyhow::Result<World> {
    let approvals = Approvals::new(
        state.clone(),
        Arc::new(InMemoryNotifier::default()),
        Arc::new(FixedClock::at(Timestamp::from_unix_millis(0))),
        Duration::from_secs(60),
    );
    let replica = Replica::default();
    let service = GuardrailsService::new(state.clone(), approvals.clone(), replica.clone());
    service.seed(&Base::default()).await?;
    service.sync().await?;
    let router = Http::new(
        SocketAddr::from(([127, 0, 0, 1], 0)),
        Arc::new(InMemoryAuth::accepting_all()),
    )
    .router(vec![service.endpoint()]);
    Ok(World {
        state,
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
        world
            .replica
            .current()
            .decide(AgentId::Liet, &write("/w/a")),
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
        world
            .replica
            .current()
            .decide(AgentId::Liet, &write("/w/a")),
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
        world
            .replica
            .current()
            .decide(AgentId::Liet, &write("/w/notes/a")),
        Decision::Ask(_)
    ));

    let id = ApprovalId::parse(body["approval"].as_str().unwrap_or_default())?;
    world.approvals.answer(id, true, None).await?;
    world.service.sync().await?;

    assert_eq!(
        world
            .replica
            .current()
            .decide(AgentId::Liet, &write("/w/notes/a")),
        Decision::Allow
    );
    assert!(matches!(
        world
            .replica
            .current()
            .decide(AgentId::Liet, &write("/w/other/a")),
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

#[tokio::test]
async fn a_base_with_a_rule_that_cannot_hold_is_refused() -> anyhow::Result<()> {
    let world = world().await?;
    for rule in [
        json!({"effect": "allow", "under": "relative/dir"}),
        json!({"effect": "deny", "actions": ["run"], "command": "  "}),
        json!({"effect": "deny", "under": "/work/../etc"}),
    ] {
        let (status, _) = send(
            &world.router,
            "PUT",
            "/guardrails",
            &json!({"rules": [rule]}),
        )
        .await?;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{rule}");
    }
    let (_, shown) = send(&world.router, "GET", "/guardrails", &Value::Null).await?;
    assert_eq!(shown["rules"], json!([]));
    Ok(())
}

#[tokio::test]
async fn a_base_whose_rule_cannot_hold_is_not_seeded() -> anyhow::Result<()> {
    let world = world().await?;
    let base: Base = serde_json::from_value(json!({"rules": [
        {"effect": "deny", "actions": ["run"], "command": " "}
    ]}))?;

    let seeded = world.service.seed(&base).await;

    assert!(matches!(
        seeded,
        Err(sietch_daemon::GuardrailsServiceError::InvalidBase(_))
    ));
    Ok(())
}

/// A place that keeps the state in memory, but cannot keep anything under `prefix`.
#[derive(Debug)]
struct Refusing {
    kept: InMemoryDurable,
    prefix: Key,
}

impl Durable for Refusing {
    fn load(&self) -> BoxFuture<'_, Result<Loaded, DurableError>> {
        self.kept.load()
    }

    fn save<'a>(
        &'a self,
        key: &'a Key,
        version: Version,
        value: Option<&'a [u8]>,
    ) -> BoxFuture<'a, Result<(), DurableError>> {
        if key.is_under(&self.prefix) {
            let error = DurableError::from(StorageError::Operation {
                backend: "test",
                source: Box::new(io::Error::other("the disk is full")),
            });
            return Box::pin(async move { Err(error) });
        }
        self.kept.save(key, version, value)
    }
}

#[tokio::test]
async fn a_proposal_that_cannot_be_kept_leaves_nothing_for_pedro_to_answer() -> anyhow::Result<()> {
    let durable = Arc::new(Refusing {
        kept: InMemoryDurable::default(),
        prefix: Key::parse("guardrails/proposals")?,
    });
    let world = world_on(State::start_kept(durable).await?).await?;

    let (status, _) = send(
        &world.router,
        "POST",
        "/guardrails/projects",
        &json!({"project": "/w/notes", "rule": {"effect": "allow"}}),
    )
    .await?;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(world.approvals.pending()?, Vec::new());
    Ok(())
}

const POLICY: SupervisionPolicy = SupervisionPolicy {
    heartbeat: Duration::from_secs(1),
    stale_after: Duration::from_secs(3),
    ready_timeout: Duration::from_secs(10),
};

/// The Guardrails service, supervised without serving its endpoint.
struct Unserved(GuardrailsService);

impl Service for Unserved {
    type Transport = ();

    fn name(&self) -> &'static str {
        self.0.name()
    }

    fn endpoint(&self) {}

    async fn run(
        &self,
        supervisor: Supervisor,
        cancel: CancellationToken,
    ) -> Result<(), ServiceError> {
        self.0.run(supervisor, cancel).await
    }
}

#[tokio::test(start_paused = true)]
async fn a_failed_sync_stays_degraded_across_heartbeats() -> anyhow::Result<()> {
    let world = world().await?;
    let mut registry = Registry::new(POLICY);
    registry.register(Unserved(world.service.clone()))?;
    let health = registry.health();
    tokio::spawn(registry.run(std::future::pending()));
    tokio::time::sleep(POLICY.heartbeat * 3).await;
    let guardrails = |report: &sietch_daemon::HealthReport| {
        report
            .services()
            .iter()
            .find(|service| service.name() == "guardrails")
            .map(ServiceHealth::health)
            .cloned()
    };
    assert_eq!(guardrails(&health.current()), Some(Health::up()));

    world
        .state
        .put(
            &Key::parse("guardrails/base")?,
            &"not a base",
            Expected::Any,
        )
        .await?;
    tokio::time::sleep(POLICY.heartbeat * 5).await;

    assert_eq!(
        guardrails(&health.current()),
        Some(Health::degraded("the replica could not be synced"))
    );
    Ok(())
}
