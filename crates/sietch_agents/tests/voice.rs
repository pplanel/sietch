//! The voice through the free agent: `speak` is judged by the guardrails as an action of its own,
//! the audio comes in the answer, the words go to history and the cost to the ledger.

use std::sync::Arc;

use futures::TryStreamExt as _;
use serde_json::json;
use sietch_agents::{AnswerEvent, FreeAgent, Query, ToolOutcome, Voice};
use sietch_common::{AgentId, FixedClock, Timestamp};
use sietch_context::Context;
use sietch_guardrails::Guardrails;
use sietch_history::{HistoryEvent, InMemoryHistory};
use sietch_model::{CallReport, ModelEvent, ModelId, ScriptedModel, ToolCall, Usage};
use sietch_observability::{
    InMemoryLedger, ModelPrice, Observability, PriceTable, UsdPerMillionTokens,
};
use sietch_voice::{Audio, ScriptedSpeech, Speech, SpeechError, SpeechRequest};

const AT: Timestamp = Timestamp::from_unix_millis(0);
const SPEAKING: &str = r#"{"rules": [{"effect": "allow", "actions": ["speak"]}]}"#;

fn voice_model() -> anyhow::Result<ModelId> {
    Ok(ModelId::parse("gemini-tts")?)
}

/// The test model's prices, and the voice's: 1 and 20 dollars per million input and output tokens.
fn prices() -> anyhow::Result<PriceTable> {
    let price = UsdPerMillionTokens::parse;
    Ok(test_support::prices()?.with(
        voice_model()?,
        ModelPrice {
            input: price("1")?,
            output: price("20")?,
            cache_read: price("0")?,
            cache_write: price("0")?,
        },
    ))
}

fn finished() -> anyhow::Result<ModelEvent> {
    Ok(ModelEvent::Finished(CallReport {
        model: test_support::model_id()?,
        usage: Usage::default(),
        reasoning: String::new(),
    }))
}

/// A model that calls `speak` with `input`, then answers "ok".
fn speaking(input: &serde_json::Value) -> anyhow::Result<ScriptedModel> {
    let call = ToolCall {
        id: "toolu_1".into(),
        name: "speak".into(),
        input: input.to_string(),
    };
    Ok(ScriptedModel::new()
        .reply([Ok(ModelEvent::ToolCall(call)), Ok(finished()?)])
        .reply([Ok(ModelEvent::Text("ok".into())), Ok(finished()?)]))
}

fn spoken() -> anyhow::Result<Speech> {
    Ok(Speech {
        audio: Audio::new("audio/wav", "UklGR"),
        model: voice_model()?,
        usage: Usage {
            input_tokens: 10,
            output_tokens: 1_000,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        },
    })
}

struct World {
    model: Arc<ScriptedModel>,
    speech: Arc<ScriptedSpeech>,
    history: Arc<InMemoryHistory>,
    ledger: Arc<InMemoryLedger>,
    agent: FreeAgent,
}

async fn world(model: ScriptedModel, speech: ScriptedSpeech, rules: &str) -> anyhow::Result<World> {
    let identity = test_support::identity(&[(AgentId::Liet, "I am Liet.")], &[]).await?;
    let model = Arc::new(model);
    let speech = Arc::new(speech);
    let history = Arc::new(InMemoryHistory::default());
    let ledger = Arc::new(InMemoryLedger::default());
    let voice = Voice::new(speech.clone(), Guardrails::from_json(rules)?).with_style("calm");
    let agent = FreeAgent::new(
        Context::new(identity),
        model.clone(),
        history.clone(),
        Observability::new(prices()?, ledger.clone()),
        Arc::new(FixedClock::at(AT)),
    )
    .with_voice(voice);
    Ok(World {
        model,
        speech,
        history,
        ledger,
        agent,
    })
}

async fn ask(agent: &FreeAgent) -> anyhow::Result<Vec<AnswerEvent>> {
    let answer = agent.query(AgentId::Liet, Query::parse("Bom dia")?).await?;
    let events: Vec<AnswerEvent> = answer.try_collect().await?;
    Ok(events
        .into_iter()
        .filter(|event| !matches!(event, AnswerEvent::Conversation(_)))
        .collect())
}

#[tokio::test]
async fn an_allowed_speak_streams_the_audio_and_records_the_words_and_the_cost()
-> anyhow::Result<()> {
    let world = world(
        speaking(&json!({"text": "Bom dia, Pedro."}))?,
        ScriptedSpeech::new().reply(Ok(spoken()?)),
        SPEAKING,
    )
    .await?;

    let events = ask(&world.agent).await?;

    let records = world.ledger.records();
    assert_eq!(records.len(), 3, "the two model calls and the speech");
    assert_eq!(records[1].model, voice_model()?);
    // 10×1 + 1000×20 = 20010 dollars per million tokens
    assert_eq!(records[1].cost.to_string(), "$0.020010000000");
    assert_eq!(
        events,
        vec![
            AnswerEvent::Call {
                cost: records[0].cost,
                reasoning: String::new()
            },
            AnswerEvent::Tool {
                name: "speak".into(),
                outcome: ToolOutcome::Ran
            },
            AnswerEvent::Speech {
                text: "Bom dia, Pedro.".into(),
                audio: Audio::new("audio/wav", "UklGR"),
            },
            AnswerEvent::Call {
                cost: records[1].cost,
                reasoning: String::new()
            },
            AnswerEvent::Text("ok".into()),
            AnswerEvent::Call {
                cost: records[2].cost,
                reasoning: String::new()
            },
            AnswerEvent::Done,
        ]
    );
    assert_eq!(
        world.speech.requests(),
        vec![SpeechRequest::new("Bom dia, Pedro.").with_style("calm")]
    );

    let used = world
        .history
        .entries()
        .into_iter()
        .find_map(|entry| match entry.event {
            HistoryEvent::UsedTool { input, outcome, .. } => Some((input, outcome)),
            _ => None,
        });
    let Some((input, outcome)) = used else {
        anyhow::bail!("the speak call should be in history");
    };
    assert!(input.contains("Bom dia, Pedro."), "{input}");
    assert_eq!(outcome, "said aloud");
    let everything = format!("{:?}", world.history.entries());
    assert!(!everything.contains("UklGR"), "no audio in history");
    Ok(())
}

#[tokio::test]
async fn speak_is_offered_only_to_an_agent_with_a_voice() -> anyhow::Result<()> {
    let world = world(
        ScriptedModel::new().reply([Ok(finished()?)]),
        ScriptedSpeech::new(),
        SPEAKING,
    )
    .await?;

    ask(&world.agent).await?;

    let offered = |request: &sietch_model::ModelRequest| {
        request.tools().iter().any(|tool| tool.name == "speak")
    };
    assert!(offered(&world.model.requests()[0]));

    let model = Arc::new(ScriptedModel::new().reply([Ok(finished()?)]));
    let silent = FreeAgent::new(
        Context::new(test_support::identity(&[(AgentId::Liet, "I am Liet.")], &[]).await?),
        model.clone(),
        Arc::new(InMemoryHistory::default()),
        Observability::new(prices()?, Arc::new(InMemoryLedger::default())),
        Arc::new(FixedClock::at(AT)),
    );
    ask(&silent).await?;
    assert!(!offered(&model.requests()[0]));
    Ok(())
}

#[tokio::test]
async fn without_a_rule_for_speak_and_no_one_to_ask_it_is_refused_and_nothing_is_said()
-> anyhow::Result<()> {
    let world = world(
        speaking(&json!({"text": "Bom dia, Pedro."}))?,
        ScriptedSpeech::new().reply(Ok(spoken()?)),
        r#"{"rules": [{"effect": "allow", "under": "/"}]}"#,
    )
    .await?;

    let events = ask(&world.agent).await?;

    assert!(events.contains(&AnswerEvent::Tool {
        name: "speak".into(),
        outcome: ToolOutcome::Refused(
            "needs Pedro's approval, which cannot be asked here: no rule covers this speak".into()
        ),
    }));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, AnswerEvent::Speech { .. }))
    );
    assert_eq!(world.speech.requests(), vec![]);
    assert_eq!(world.ledger.records().len(), 2, "only the model calls");
    Ok(())
}

#[tokio::test]
async fn a_voice_that_cannot_speak_fails_the_tool_and_the_answer_goes_on() -> anyhow::Result<()> {
    let world = world(
        speaking(&json!({"text": "Bom dia, Pedro."}))?,
        ScriptedSpeech::new().reply(Err(SpeechError::Refused {
            message: "insufficient credits".into(),
        })),
        SPEAKING,
    )
    .await?;

    let events = ask(&world.agent).await?;

    assert!(events.contains(&AnswerEvent::Tool {
        name: "speak".into(),
        outcome: ToolOutcome::Failed,
    }));
    assert!(events.contains(&AnswerEvent::Text("ok".into())));
    assert_eq!(events.last(), Some(&AnswerEvent::Done));
    let Some(sietch_model::Message::ToolResults(results)) =
        world.model.requests()[1].messages().last().cloned()
    else {
        anyhow::bail!("the second call should end with the tool results");
    };
    assert!(
        results[0].content.contains("insufficient credits"),
        "{}",
        results[0].content
    );
    assert_eq!(
        world.ledger.records().len(),
        2,
        "nothing spoken, nothing billed"
    );
    Ok(())
}

#[tokio::test]
async fn blank_words_are_refused_before_the_guardrails() -> anyhow::Result<()> {
    let world = world(
        speaking(&json!({"text": "  "}))?,
        ScriptedSpeech::new(),
        SPEAKING,
    )
    .await?;

    let events = ask(&world.agent).await?;

    assert!(events.contains(&AnswerEvent::Tool {
        name: "speak".into(),
        outcome: ToolOutcome::Refused("invalid input for speak: the text is blank".into()),
    }));
    assert_eq!(world.speech.requests(), vec![]);
    Ok(())
}
