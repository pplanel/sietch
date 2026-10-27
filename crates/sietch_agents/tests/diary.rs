//! The diary tools through the free agent: writing runs outside the conversation, searching
//! brings entries back at the end of the context.

use std::sync::Arc;

use futures::TryStreamExt as _;
use serde_json::json;
use sietch_agents::{AnswerEvent, Diary, FreeAgent, Query, ToolOutcome};
use sietch_common::{AgentId, FixedClock, Timestamp};
use sietch_context::Context;
use sietch_history::InMemoryHistory;
use sietch_identity::{DiaryEntry, Identity};
use sietch_model::{CallReport, Message, ModelEvent, ScriptedModel, ToolCall, Usage};
use sietch_observability::{InMemoryLedger, Observability};

const AT: Timestamp = Timestamp::from_unix_millis(0);

fn finished() -> anyhow::Result<ModelEvent> {
    Ok(ModelEvent::Finished(CallReport {
        model: test_support::model_id()?,
        usage: Usage::default(),
        reasoning: String::new(),
    }))
}

/// A model that calls `name` with `input`, then answers "ok".
fn calling(name: &str, input: &serde_json::Value) -> anyhow::Result<ScriptedModel> {
    let call = ToolCall {
        id: "toolu_1".into(),
        name: name.into(),
        input: input.to_string(),
    };
    Ok(ScriptedModel::new()
        .reply([Ok(ModelEvent::ToolCall(call)), Ok(finished()?)])
        .reply([Ok(ModelEvent::Text("ok".into())), Ok(finished()?)]))
}

async fn agent(model: Arc<ScriptedModel>) -> anyhow::Result<(FreeAgent, Identity)> {
    let identity = test_support::identity(&[(AgentId::Liet, "I am Liet.")], &[]).await?;
    let clock = Arc::new(FixedClock::at(AT));
    let agent = FreeAgent::new(
        Context::new(identity.clone()),
        model,
        Arc::new(InMemoryHistory::default()),
        Observability::new(test_support::prices()?, Arc::new(InMemoryLedger::default())),
        clock.clone(),
    )
    .with_diary(Diary::new(identity.clone(), clock));
    Ok((agent, identity))
}

async fn ask(agent: &FreeAgent) -> anyhow::Result<Vec<AnswerEvent>> {
    let answer = agent
        .query(AgentId::Liet, Query::parse("How was today?")?)
        .await?;
    seen(answer).await
}

/// The events of `answer` the caller sees, without each call's cost and the whole conversation.
async fn seen(answer: sietch_agents::Answer) -> anyhow::Result<Vec<AnswerEvent>> {
    let events: Vec<AnswerEvent> = answer.try_collect().await?;
    Ok(events
        .into_iter()
        .filter(|event| {
            !matches!(
                event,
                AnswerEvent::Call { .. } | AnswerEvent::Conversation(_)
            )
        })
        .collect())
}

#[tokio::test]
async fn writing_the_diary_happens_outside_the_conversation() -> anyhow::Result<()> {
    let model = Arc::new(calling(
        "write_diary",
        &json!({"text": "We closed ticket 03.", "evidence": "the gate went green"}),
    )?);
    let (agent, identity) = agent(model.clone()).await?;

    let events = ask(&agent).await?;

    assert_eq!(
        events[0],
        AnswerEvent::Tool {
            name: "write_diary".into(),
            outcome: ToolOutcome::Ran
        }
    );
    let Some(Message::ToolResults(results)) = model.requests()[1].messages().last().cloned() else {
        anyhow::bail!("the second call should end with the tool results");
    };
    assert!(
        !results[0].content.contains("ticket 03"),
        "{}",
        results[0].content
    );
    // The write runs on its own task; give it the turns it needs.
    for _ in 0..100 {
        if !identity
            .search_diary(AgentId::Liet, "ticket", 5)
            .await?
            .is_empty()
        {
            return Ok(());
        }
        tokio::task::yield_now().await;
    }
    anyhow::bail!("the entry never reached the diary")
}

#[tokio::test]
async fn an_entry_without_evidence_is_refused_to_the_agent() -> anyhow::Result<()> {
    let model = Arc::new(calling(
        "write_diary",
        &json!({"text": "I felt great.", "evidence": ""}),
    )?);
    let (agent, identity) = agent(model).await?;

    let events = ask(&agent).await?;

    assert_eq!(
        events[0],
        AnswerEvent::Tool {
            name: "write_diary".into(),
            outcome: ToolOutcome::Failed
        }
    );
    assert_eq!(
        identity.search_diary(AgentId::Liet, "great", 5).await?,
        Vec::<String>::new()
    );
    Ok(())
}

#[tokio::test]
async fn what_a_search_finds_comes_at_the_end_of_the_context() -> anyhow::Result<()> {
    let model = Arc::new(calling("search_diary", &json!({"query": "spice"}))?);
    let (agent, identity) = agent(model.clone()).await?;
    identity
        .write_diary(
            AgentId::Liet,
            DiaryEntry::new("The spice must flow.", "a book on the shelf")?,
            AT,
        )
        .await?;

    ask(&agent).await?;

    let second = &model.requests()[1];
    let Some(Message::ToolResults(results)) = second.messages().last() else {
        anyhow::bail!("the second call should end with the tool results");
    };
    assert!(results[0].content.contains("The spice must flow."));
    assert!(!second.system().unwrap_or_default().contains("spice"));
    Ok(())
}
