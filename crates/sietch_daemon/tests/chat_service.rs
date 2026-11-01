//! The Chat service, driven through the HTTP transport's router with in-memory implementations
//! behind it: `POST /query` reaches the free agent only for an authenticated caller.

use std::{net::SocketAddr, sync::Arc, time::Duration};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
    response::Response,
};
use futures::{StreamExt as _, stream};
use http_body_util::BodyExt;
use secrecy::SecretString;
use sietch_agents::FreeAgent;
use sietch_auth::{Auth, InMemoryAuth, TokenAuth};
use sietch_common::{AgentId, FixedClock, Timestamp};
use sietch_context::Context;
use sietch_daemon::{
    ChatService, HttpService as _, Registry, Served, ServiceKind, ServiceSpec, SupervisionPolicy,
    Supervisor,
};
use sietch_history::{HistoryEvent, InMemoryHistory};
use sietch_model::{
    CallReport, ModelError, ModelEvent, ModelId, ModelProvider, ModelRequest, ModelStream,
    ScriptedModel, Usage,
};
use sietch_observability::{InMemoryLedger, Observability};
use sietch_state::State;
use sietch_transport::{Http, HttpRoutes};
use tower::ServiceExt;

const ASK_HI: &str = r#"{"agent": "liet", "query": "Hi"}"#;

struct World {
    model: Arc<ScriptedModel>,
    history: Arc<InMemoryHistory>,
    ledger: Arc<InMemoryLedger>,
    router: Router,
}

impl World {
    async fn send(&self, token: Option<&str>, body: &str) -> anyhow::Result<Response> {
        let mut request = Request::post("/query").header(header::CONTENT_TYPE, "application/json");
        if let Some(token) = token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let request = request.body(Body::from(body.to_owned()))?;
        Ok(self.router.clone().oneshot(request).await?)
    }
}

fn model_id() -> anyhow::Result<ModelId> {
    test_support::model_id()
}

/// A daemon hosting every agent that has an identity: Liet and Duncan. Thufir has none.
async fn world(auth: impl Auth + 'static, model: ScriptedModel) -> anyhow::Result<World> {
    world_serving(auth, model, None).await
}

/// A daemon started for `only`, as `sietch --as <agent>`, or hosting all when it is `None`.
async fn world_serving(
    auth: impl Auth + 'static,
    model: ScriptedModel,
    only: Option<AgentId>,
) -> anyhow::Result<World> {
    let prices = test_support::prices()?;
    let model = Arc::new(model);
    let history = Arc::new(InMemoryHistory::default());
    let ledger = Arc::new(InMemoryLedger::default());
    let imported = [
        (AgentId::Liet, "I am Liet."),
        (AgentId::Duncan, "I am Duncan."),
    ];
    let identity = test_support::identity(&imported, &[]).await?;
    let served = Served::resolve(&identity, only).await?;
    let agent = FreeAgent::new(
        Context::new(identity),
        model.clone(),
        history.clone(),
        Observability::new(prices, ledger.clone()),
        Arc::new(FixedClock::at(Timestamp::from_unix_millis(0))),
    );
    Ok(World {
        model,
        history,
        ledger,
        router: serve(
            &Http::new(SocketAddr::from(([127, 0, 0, 1], 0)), Arc::new(auth)),
            ChatService::new(agent, served).routes(),
        )?,
    })
}

fn liet() -> anyhow::Result<ScriptedModel> {
    let finished = ModelEvent::Finished(CallReport {
        model: model_id()?,
        usage: Usage {
            input_tokens: 3,
            output_tokens: 5,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        },
        reasoning: "A greeting.".into(),
    });
    Ok(ScriptedModel::new().reply([
        Ok(ModelEvent::Reasoning("A greeting.".into())),
        Ok(ModelEvent::Text("Hello, ".into())),
        Ok(ModelEvent::Text("Pedro.".into())),
        Ok(finished),
    ]))
}

async fn body(response: Response) -> anyhow::Result<String> {
    let bytes = response.into_body().collect().await?.to_bytes();
    Ok(String::from_utf8(bytes.to_vec())?)
}

#[tokio::test]
async fn an_authenticated_query_streams_the_answer_as_sse() -> anyhow::Result<()> {
    let world = world(TokenAuth::new(SecretString::from("tok")), liet()?).await?;

    let response = world.send(Some("tok"), ASK_HI).await?;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/event-stream"
    );
    assert_eq!(
        body(response).await?,
        "event: reasoning\ndata: {\"text\":\"A greeting.\"}\n\n\
         event: text\ndata: {\"text\":\"Hello, \"}\n\n\
         event: text\ndata: {\"text\":\"Pedro.\"}\n\n\
         event: done\ndata: {}\n\n"
    );
    assert_eq!(
        world.history.entries()[1].event,
        HistoryEvent::Answered {
            text: "Hello, Pedro.".into()
        }
    );
    assert_eq!(world.ledger.records().len(), 1);
    assert_eq!(
        world.model.requests(),
        vec![ModelRequest::new("Hi").with_system("I am Liet.")]
    );
    Ok(())
}

#[tokio::test]
async fn a_call_without_a_token_is_refused_before_the_model() -> anyhow::Result<()> {
    let world = world(InMemoryAuth::accepting_all(), liet()?).await?;

    let response = world.send(None, ASK_HI).await?;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[header::WWW_AUTHENTICATE], "Bearer");
    assert_eq!(world.model.requests(), vec![]);
    assert_eq!(world.history.entries(), vec![]);
    Ok(())
}

#[tokio::test]
async fn a_wrong_token_is_refused() -> anyhow::Result<()> {
    let world = world(TokenAuth::new(SecretString::from("tok")), liet()?).await?;

    let response = world.send(Some("nope"), ASK_HI).await?;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(world.model.requests(), vec![]);
    Ok(())
}

#[tokio::test]
async fn auth_is_checked_before_the_body() -> anyhow::Result<()> {
    let world = world(InMemoryAuth::refusing_all(), liet()?).await?;

    let response = world.send(Some("x"), "not json").await?;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn a_credential_that_is_not_a_bearer_token_is_refused() -> anyhow::Result<()> {
    let world = world(InMemoryAuth::accepting_all(), liet()?).await?;
    let request = Request::post("/query")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Basic cGVkcm86dG9r")
        .body(Body::from(ASK_HI))?;

    let response = world.router.clone().oneshot(request).await?;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[header::WWW_AUTHENTICATE], "Bearer");
    assert_eq!(world.model.requests(), vec![]);
    Ok(())
}

#[tokio::test]
async fn a_blank_or_malformed_query_is_a_bad_request() -> anyhow::Result<()> {
    for bad in [
        r#"{"agent": "liet", "query": "  "}"#,
        r#"{"agent": "liet", "question": "Hi"}"#,
        r#"{"query": "Hi"}"#,
        r#"{"agent": "paul", "query": "Hi"}"#,
    ] {
        let world = world(InMemoryAuth::accepting_all(), liet()?).await?;
        let response = world.send(Some("x"), bad).await?;
        assert!(
            response.status().is_client_error(),
            "{bad}: {}",
            response.status()
        );
        assert_eq!(world.model.requests(), vec![]);
    }
    Ok(())
}

#[tokio::test]
async fn a_reply_that_breaks_off_ends_with_an_error_event() -> anyhow::Result<()> {
    let model = ScriptedModel::new().reply([
        Ok(ModelEvent::Text("Hel".into())),
        Err(ModelError::Reply("connection reset".into())),
    ]);
    let world = world(InMemoryAuth::accepting_all(), model).await?;

    let response = world.send(Some("x"), ASK_HI).await?;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        body(response).await?,
        "event: text\ndata: {\"text\":\"Hel\"}\n\n\
         event: error\ndata: {\"error\":\"the model call failed: the model reply failed: \
         connection reset\"}\n\n"
    );
    Ok(())
}

#[tokio::test]
async fn an_answer_is_recorded_even_if_the_client_leaves() -> anyhow::Result<()> {
    let world = world(InMemoryAuth::accepting_all(), liet()?).await?;

    let response = world.send(Some("x"), ASK_HI).await?;
    let mut stream = response.into_body();
    let first = stream.frame().await;
    assert!(first.is_some(), "the answer should have started");
    drop(stream);

    // Let the turn run on without the client; every fake behind it answers at once.
    for _ in 0..100 {
        if world.ledger.records().len() == 1 {
            break;
        }
        tokio::task::yield_now().await;
    }

    assert_eq!(
        world.history.entries()[1].event,
        HistoryEvent::Answered {
            text: "Hello, Pedro.".into()
        }
    );
    assert_eq!(world.ledger.records().len(), 1);
    Ok(())
}

#[tokio::test]
async fn each_agent_answers_with_its_own_core() -> anyhow::Result<()> {
    let world = world(InMemoryAuth::accepting_all(), liet()?).await?;

    let response = world
        .send(Some("x"), r#"{"agent": "duncan", "query": "Hi"}"#)
        .await?;

    assert_eq!(response.status(), StatusCode::OK);
    body(response).await?;
    assert_eq!(
        world.model.requests(),
        vec![ModelRequest::new("Hi").with_system("I am Duncan.")]
    );
    Ok(())
}

#[tokio::test]
async fn a_daemon_started_for_one_agent_refuses_the_others() -> anyhow::Result<()> {
    let world = world_serving(InMemoryAuth::accepting_all(), liet()?, Some(AgentId::Liet)).await?;

    let response = world
        .send(Some("x"), r#"{"agent": "duncan", "query": "Hi"}"#)
        .await?;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(world.model.requests(), vec![]);
    assert_eq!(world.history.entries(), vec![]);
    Ok(())
}

#[tokio::test]
async fn an_agent_without_an_identity_is_not_served() -> anyhow::Result<()> {
    let world = world(InMemoryAuth::accepting_all(), liet()?).await?;

    let response = world
        .send(Some("x"), r#"{"agent": "thufir", "query": "Hi"}"#)
        .await?;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(world.model.requests(), vec![]);
    Ok(())
}

/// `routes` mounted on `http`, served by the router returned; they stay mounted while it lives.
fn serve(http: &Http, routes: HttpRoutes) -> anyhow::Result<Router> {
    let mounted = Arc::new(http.routes().mount(routes)?);
    Ok(http.dispatcher().layer(axum::Extension(mounted)))
}

/// A model that says one word, then never finishes.
#[derive(Debug)]
struct Hanging;

impl ModelProvider for Hanging {
    fn stream(&self, _request: ModelRequest) -> ModelStream {
        stream::iter([Ok(ModelEvent::Text("Hel".into()))])
            .chain(stream::pending())
            .boxed()
    }
}

#[tokio::test(start_paused = true)]
async fn stopping_the_service_ends_the_answers_it_is_streaming() -> anyhow::Result<()> {
    let identity = test_support::identity(&[(AgentId::Liet, "I am Liet.")], &[]).await?;
    let served = Served::resolve(&identity, None).await?;
    let agent = FreeAgent::new(
        Context::new(identity),
        Arc::new(Hanging),
        Arc::new(InMemoryHistory::default()),
        Observability::new(test_support::prices()?, Arc::new(InMemoryLedger::default())),
        Arc::new(FixedClock::at(Timestamp::from_unix_millis(0))),
    );
    let chat = ChatService::new(agent, served);
    let state = State::start();
    let registry = Registry::boot(
        move |_: &ServiceSpec| ServiceKind::http(chat.clone()),
        state.clone(),
        vec![ServiceSpec::Chat],
    )
    .await?;
    let http = Http::new(
        SocketAddr::from(([127, 0, 0, 1], 0)),
        Arc::new(InMemoryAuth::accepting_all()),
    );
    let supervisor = Supervisor::new(SupervisionPolicy::default(), http.clone());
    tokio::spawn(supervisor.run(registry.clone(), state, std::future::pending()));
    tokio::time::sleep(Duration::from_secs(1)).await;

    let request = Request::post("/query")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer any")
        .body(Body::from(ASK_HI))?;
    let response = http.dispatcher().oneshot(request).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let mut answer = response.into_body();
    let mut seen = String::new();
    while !seen.contains("Hel") {
        let frame = answer
            .frame()
            .await
            .ok_or_else(|| anyhow::anyhow!("the stream ended before the first word"))??;
        if let Ok(data) = frame.into_data() {
            seen.push_str(&String::from_utf8_lossy(&data));
        }
    }

    let chat = registry
        .snapshot()
        .entries()
        .first()
        .map(|entry| entry.id.clone())
        .ok_or_else(|| anyhow::anyhow!("the chat is not registered"))?;
    registry.deregister(&chat).await?;

    // The model never finishes: only the service stopping ends the stream.
    tokio::time::timeout(Duration::from_secs(30), answer.collect()).await??;
    Ok(())
}
