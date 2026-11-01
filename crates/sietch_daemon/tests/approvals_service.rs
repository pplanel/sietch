//! The Approvals service through the HTTP transport's router: Pedro lists what waits and answers.

use std::{net::SocketAddr, sync::Arc, time::Duration};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sietch_approvals::{Answer, Approvals, InMemoryNotifier};
use sietch_auth::InMemoryAuth;
use sietch_common::{AgentId, FixedClock, Timestamp};
use sietch_daemon::{ApprovalsService, HttpService as _};
use sietch_state::State;
use sietch_transport::{Http, HttpRoutes};
use tower::ServiceExt as _;

fn router(approvals: &Approvals) -> anyhow::Result<Router> {
    let http = Http::new(
        SocketAddr::from(([127, 0, 0, 1], 0)),
        Arc::new(InMemoryAuth::accepting_all()),
    );
    serve(&http, ApprovalsService::new(approvals.clone()).routes())
}

/// `routes` mounted on `http`, served by the router returned; they stay mounted while it lives.
fn serve(http: &Http, routes: HttpRoutes) -> anyhow::Result<Router> {
    let mounted = Arc::new(http.routes().mount(routes)?);
    Ok(http.dispatcher().layer(axum::Extension(mounted)))
}

async fn send(router: &Router, request: Request<Body>) -> anyhow::Result<(StatusCode, Value)> {
    let response = router.clone().oneshot(request).await?;
    let status = response.status();
    let bytes = response.into_body().collect().await?.to_bytes();
    Ok((status, serde_json::from_slice(&bytes)?))
}

fn get() -> anyhow::Result<Request<Body>> {
    Ok(Request::get("/approvals")
        .header(header::AUTHORIZATION, "Bearer any")
        .body(Body::empty())?)
}

fn post(id: &str, body: &Value) -> anyhow::Result<Request<Body>> {
    Ok(Request::post(format!("/approvals/{id}"))
        .header(header::AUTHORIZATION, "Bearer any")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))?)
}

#[tokio::test]
async fn pedro_lists_and_answers_what_waits_for_him() -> anyhow::Result<()> {
    let approvals = Approvals::new(
        State::start(),
        Arc::new(InMemoryNotifier::default()),
        Arc::new(FixedClock::at(Timestamp::from_unix_millis(0))),
        Duration::from_secs(60),
    );
    let router = router(&approvals)?;
    let asker = approvals.clone();
    let asking = tokio::spawn(async move {
        asker
            .ask(
                AgentId::Duncan,
                "shell `cargo publish`".into(),
                "publishing is Pedro's call".into(),
            )
            .await
    });
    let mut listed = Value::Null;
    for _ in 0..100 {
        let (_, body) = send(&router, get()?).await?;
        if body.as_array().is_some_and(|pending| !pending.is_empty()) {
            listed = body;
            break;
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(listed[0]["agent"], "duncan");
    assert_eq!(listed[0]["status"], "pending");
    let id = listed[0]["id"].as_str().unwrap_or_default().to_owned();

    let (status, _) = send(
        &router,
        post(&id, &json!({"approve": false, "reason": "not yet"}))?,
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(asking.await??, Answer::Refused("not yet".into()));

    let (again, _) = send(&router, post(&id, &json!({"approve": true}))?).await?;
    assert_eq!(again, StatusCode::CONFLICT);
    let (missing, _) = send(
        &router,
        post(
            "67e55044-10b1-426f-9247-bb680e5fe0c8",
            &json!({"approve": true}),
        )?,
    )
    .await?;
    assert_eq!(missing, StatusCode::NOT_FOUND);
    let (_, empty) = send(&router, get()?).await?;
    assert_eq!(empty, json!([]));
    Ok(())
}

#[tokio::test]
async fn an_approval_nobody_waits_for_cannot_be_answered() -> anyhow::Result<()> {
    let notifier = Arc::new(InMemoryNotifier::default());
    let approvals = Approvals::new(
        State::start(),
        notifier.clone(),
        Arc::new(FixedClock::at(Timestamp::from_unix_millis(0))),
        Duration::from_millis(1),
    );
    let router = router(&approvals)?;
    let answer = approvals
        .ask(
            AgentId::Liet,
            "shell `rm -r build`".into(),
            "Pedro decides".into(),
        )
        .await?;
    assert_eq!(answer, Answer::TimedOut);
    let id = notifier
        .sent()
        .first()
        .map(|approval| approval.id.to_string())
        .ok_or_else(|| anyhow::anyhow!("Pedro should have been alerted"))?;

    let (status, _) = send(&router, post(&id, &json!({"approve": true}))?).await?;

    assert_eq!(status, StatusCode::GONE);
    Ok(())
}
