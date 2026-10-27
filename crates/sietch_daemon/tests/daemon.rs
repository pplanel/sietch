//! The daemon core, driven through its interface with no transport: in-memory implementations
//! behind it, a scripted model and a fixed clock.

use std::sync::Arc;

use futures::StreamExt;
use sietch_agents::{AnswerEvent, FreeAgent, QueryError};
use sietch_common::{AgentId, FixedClock, Timestamp};
use sietch_context::Context;
use sietch_daemon::{Daemon, DaemonError, Served};
use sietch_history::InMemoryHistory;
use sietch_model::{CallReport, ModelEvent, ModelRequest, ScriptedModel, Usage};
use sietch_observability::{InMemoryLedger, Observability};

struct World {
    model: Arc<ScriptedModel>,
    daemon: Daemon,
}

/// A daemon hosting every agent that has an identity: Liet and Duncan. Thufir has none.
async fn world(model: ScriptedModel) -> anyhow::Result<World> {
    let model = Arc::new(model);
    let imported = [
        (AgentId::Liet, "I am Liet."),
        (AgentId::Duncan, "I am Duncan."),
    ];
    let identity = test_support::identity(&imported, &[]).await?;
    let served = Served::resolve(&identity, None).await?;
    let agent = FreeAgent::new(
        Context::new(identity),
        model.clone(),
        Arc::new(InMemoryHistory::default()),
        Observability::new(test_support::prices()?, Arc::new(InMemoryLedger::default())),
        Arc::new(FixedClock::at(Timestamp::from_unix_millis(0))),
    );
    Ok(World {
        model,
        daemon: Daemon::new(agent, served),
    })
}

fn liet() -> anyhow::Result<ScriptedModel> {
    let finished = ModelEvent::Finished(CallReport {
        model: test_support::model_id()?,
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

#[tokio::test]
async fn a_query_to_a_served_agent_streams_its_answer() -> anyhow::Result<()> {
    let world = world(liet()?).await?;

    let answer = world.daemon.query(AgentId::Liet, "Hi").await?;
    let events: Result<Vec<_>, _> = answer.collect::<Vec<_>>().await.into_iter().collect();

    assert_eq!(
        events?,
        vec![
            AnswerEvent::Reasoning("A greeting.".into()),
            AnswerEvent::Text("Hello, ".into()),
            AnswerEvent::Text("Pedro.".into()),
            AnswerEvent::Done,
        ]
    );
    assert_eq!(
        world.model.requests(),
        vec![ModelRequest::new("Hi").with_system("I am Liet.")]
    );
    Ok(())
}

#[tokio::test]
async fn an_agent_the_daemon_does_not_serve_is_refused_before_the_model() -> anyhow::Result<()> {
    let world = world(liet()?).await?;

    let result = world.daemon.query(AgentId::Thufir, "Hi").await;

    assert!(matches!(
        result,
        Err(DaemonError::NotServed(AgentId::Thufir))
    ));
    assert_eq!(world.model.requests(), Vec::new());
    Ok(())
}

#[tokio::test]
async fn a_blank_query_is_refused_before_the_model() -> anyhow::Result<()> {
    let world = world(liet()?).await?;

    let result = world.daemon.query(AgentId::Liet, "   ").await;

    assert!(matches!(
        result,
        Err(DaemonError::InvalidQuery(QueryError::Blank))
    ));
    assert_eq!(world.model.requests(), Vec::new());
    Ok(())
}
