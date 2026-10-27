//! The HTTP API, driven through the router with in-memory implementations behind it.

use std::sync::Arc;

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
    response::Response,
};
use http_body_util::BodyExt;
use secrecy::SecretString;
use sietch::router;
use sietch_agents::FreeAgent;
use sietch_auth::{Auth, InMemoryAuth, TokenAuth};
use sietch_common::{FixedClock, Timestamp};
use sietch_history::{HistoryEvent, InMemoryHistory};
use sietch_model::{CallReport, ModelError, ModelEvent, ModelId, ScriptedModel, Usage};
use sietch_observability::{
    InMemoryLedger, ModelPrice, Observability, PriceTable, UsdPerMillionTokens,
};
use tower::ServiceExt;

const ASK_HI: &str = r#"{"query": "Hi"}"#;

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
    Ok(ModelId::parse("claude-opus-5-5")?)
}

fn world(auth: impl Auth + 'static, model: ScriptedModel) -> anyhow::Result<World> {
    let price = UsdPerMillionTokens::parse;
    let prices = PriceTable::default().with(
        model_id()?,
        ModelPrice {
            input: price("5")?,
            output: price("25")?,
            cache_read: price("0.50")?,
            cache_write: price("6.25")?,
        },
    );
    let model = Arc::new(model);
    let history = Arc::new(InMemoryHistory::default());
    let ledger = Arc::new(InMemoryLedger::default());
    let agent = FreeAgent::new(
        model.clone(),
        history.clone(),
        Observability::new(prices, ledger.clone()),
        Arc::new(FixedClock::at(Timestamp::from_unix_millis(0))),
    );
    Ok(World {
        model,
        history,
        ledger,
        router: router(Arc::new(auth), agent),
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
    let world = world(TokenAuth::new(SecretString::from("tok")), liet()?)?;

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
    Ok(())
}

#[tokio::test]
async fn a_call_without_a_token_is_refused_before_the_model() -> anyhow::Result<()> {
    let world = world(InMemoryAuth::accepting_all(), liet()?)?;

    let response = world.send(None, ASK_HI).await?;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[header::WWW_AUTHENTICATE], "Bearer");
    assert_eq!(world.model.requests(), vec![]);
    assert_eq!(world.history.entries(), vec![]);
    Ok(())
}

#[tokio::test]
async fn a_wrong_token_is_refused() -> anyhow::Result<()> {
    let world = world(TokenAuth::new(SecretString::from("tok")), liet()?)?;

    let response = world.send(Some("nope"), ASK_HI).await?;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(world.model.requests(), vec![]);
    Ok(())
}

#[tokio::test]
async fn auth_is_checked_before_the_body() -> anyhow::Result<()> {
    let world = world(InMemoryAuth::refusing_all(), liet()?)?;

    let response = world.send(Some("x"), "not json").await?;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn a_credential_that_is_not_a_bearer_token_is_refused() -> anyhow::Result<()> {
    let world = world(InMemoryAuth::accepting_all(), liet()?)?;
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
    for bad in [r#"{"query": "  "}"#, r#"{"question": "Hi"}"#] {
        let world = world(InMemoryAuth::accepting_all(), liet()?)?;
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
    let world = world(InMemoryAuth::accepting_all(), model)?;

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
    let world = world(InMemoryAuth::accepting_all(), liet()?)?;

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
