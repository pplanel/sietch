//! The Sessions service through the HTTP transport's router: Pedro opens a session, drives a
//! turn in which the agent proposes the end, lists what is open, and confirms the end.

use std::{net::SocketAddr, sync::Arc};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sietch_agents::{FreeAgent, Sessions};
use sietch_auth::InMemoryAuth;
use sietch_common::{AgentId, FixedClock, Timestamp};
use sietch_context::Context;
use sietch_daemon::{HttpService as _, Served, SessionsService};
use sietch_history::InMemoryHistory;
use sietch_model::{CallReport, ModelEvent, ScriptedModel, ToolCall, Usage};
use sietch_observability::{InMemoryLedger, Observability};
use sietch_state::State;
use sietch_transport::{Http, HttpRoutes};
use tower::ServiceExt as _;

async fn router(model: ScriptedModel) -> anyhow::Result<Router> {
    let identity = test_support::identity(&[(AgentId::Liet, "I am Liet.")], &[]).await?;
    let served = Served::resolve(&identity, None).await?;
    let clock = Arc::new(FixedClock::at(Timestamp::from_unix_millis(0)));
    let agent = FreeAgent::new(
        Context::new(identity),
        Arc::new(model),
        Arc::new(InMemoryHistory::default()),
        Observability::new(test_support::prices()?, Arc::new(InMemoryLedger::default())),
        clock.clone(),
    );
    let sessions = Sessions::new(State::start(), agent, clock);
    let http = Http::new(
        SocketAddr::from(([127, 0, 0, 1], 0)),
        Arc::new(InMemoryAuth::accepting_all()),
    );
    serve(&http, SessionsService::new(sessions, served).routes())
}

/// `routes` mounted on `http`, served by the router returned; they stay mounted while it lives.
fn serve(http: &Http, routes: HttpRoutes) -> anyhow::Result<Router> {
    let mounted = Arc::new(http.routes().mount(routes)?);
    Ok(http.dispatcher().layer(axum::Extension(mounted)))
}

async fn send(router: &Router, request: Request<Body>) -> anyhow::Result<(StatusCode, String)> {
    let response = router.clone().oneshot(request).await?;
    let status = response.status();
    let bytes = response.into_body().collect().await?.to_bytes();
    Ok((status, String::from_utf8(bytes.to_vec())?))
}

async fn json(router: &Router, request: Request<Body>) -> anyhow::Result<(StatusCode, Value)> {
    let (status, body) = send(router, request).await?;
    Ok((status, serde_json::from_str(&body)?))
}

fn get(path: &str) -> anyhow::Result<Request<Body>> {
    Ok(Request::get(path)
        .header(header::AUTHORIZATION, "Bearer any")
        .body(Body::empty())?)
}

fn post(path: &str, body: &Value) -> anyhow::Result<Request<Body>> {
    Ok(Request::post(path)
        .header(header::AUTHORIZATION, "Bearer any")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))?)
}

fn finished() -> anyhow::Result<ModelEvent> {
    Ok(ModelEvent::Finished(CallReport {
        model: test_support::model_id()?,
        usage: Usage {
            input_tokens: 1_000_000,
            ..Usage::default()
        },
        reasoning: "The tests are green.".into(),
    }))
}

/// An agent that proposes the end in its first turn.
fn proposing() -> anyhow::Result<ScriptedModel> {
    let propose = ToolCall {
        id: "toolu_1".into(),
        name: "propose_end".into(),
        input: json!({"summary": "Ticket 08 is closed."}).to_string(),
    };
    Ok(ScriptedModel::new()
        .reply([Ok(ModelEvent::ToolCall(propose)), Ok(finished()?)])
        .reply([Ok(ModelEvent::Text("Done.".into())), Ok(finished()?)]))
}

#[tokio::test]
async fn pedro_opens_drives_lists_and_closes_a_session() -> anyhow::Result<()> {
    let router = router(proposing()?).await?;
    let open = json!({"agent": "liet", "objective": "Close ticket 08", "project": "/work/sietch"});

    let (status, opened) = json(&router, post("/sessions", &open)?).await?;
    assert_eq!(status, StatusCode::CREATED);
    let id = opened["session"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("no session id in {opened}"))?
        .to_owned();
    let (status, _) = json(&router, post(&format!("/sessions/{id}/end"), &json!({}))?).await?;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, streamed) = send(
        &router,
        post(
            &format!("/sessions/{id}/turns"),
            &json!({"text": "Finish it."}),
        )?,
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    assert!(streamed.contains("event: tool\ndata: {\"name\":\"propose_end\""));
    assert!(streamed.ends_with("event: done\ndata: {}\n\n"));

    let (_, listed) = json(&router, get("/sessions")?).await?;
    assert_eq!(listed[0]["objective"], "Close ticket 08");
    assert_eq!(listed[0]["project"], "/work/sietch");
    assert_eq!(listed[0]["opened_by"], "pedro");
    assert_eq!(listed[0]["stage"], "end_proposed");
    assert_eq!(listed[0]["summary"], "Ticket 08 is closed.");
    assert_eq!(listed[0]["cost"], "$10.000000000000");
    assert!(listed[0].get("reasoning").is_none());
    let (_, shown) = json(&router, get(&format!("/sessions/{id}"))?).await?;
    assert_eq!(shown["reasoning"][0], "The tests are green.");

    let (status, closed) = json(&router, post(&format!("/sessions/{id}/end"), &json!({}))?).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(closed["closed"], id.as_str());
    let (_, listed) = json(&router, get("/sessions")?).await?;
    assert_eq!(listed, json!([]));
    let (status, _) = json(&router, get(&format!("/sessions/{id}"))?).await?;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, cost) = json(&router, get("/costs/liet")?).await?;
    assert_eq!(cost["cost"], "$10.000000000000");
    Ok(())
}

#[tokio::test]
async fn a_session_needs_a_served_agent_an_objective_and_a_project() -> anyhow::Result<()> {
    let router = router(ScriptedModel::new()).await?;
    let open = |agent: &str, objective: &str, project: &str| {
        post(
            "/sessions",
            &json!({"agent": agent, "objective": objective, "project": project}),
        )
    };

    let (unserved, _) = json(&router, open("duncan", "x", "/work")?).await?;
    let (blank, _) = json(&router, open("liet", " ", "/work")?).await?;
    let (relative, _) = json(&router, open("liet", "x", "work")?).await?;
    let (unknown, _) = json(&router, get("/sessions/not-a-session")?).await?;

    assert_eq!(unserved, StatusCode::NOT_FOUND);
    assert_eq!(blank, StatusCode::BAD_REQUEST);
    assert_eq!(relative, StatusCode::BAD_REQUEST);
    assert_eq!(unknown, StatusCode::NOT_FOUND);
    Ok(())
}
