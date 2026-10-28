//! Sessions through their interface: open, list, turns, the end proposed and confirmed, the
//! session's project rules, pruning, cost and reasoning. A scripted model plays the agent.

use std::{path::Path, sync::Arc};

use futures::{StreamExt as _, TryStreamExt as _};
use serde_json::json;
use sietch_agents::{
    AnswerEvent, FreeAgent, FreeAgentSessionTools, Objective, Opener, Query, SessionError,
    Sessions, Setting, Stage, ToolOutcome,
};
use sietch_common::{AgentId, FixedClock, SessionId, Timestamp};
use sietch_context::Context;
use sietch_guardrails::{Guardrails, ProjectRule};
use sietch_history::InMemoryHistory;
use sietch_model::{CallReport, Message, ModelEvent, ScriptedModel, ToolCall, Usage};
use sietch_observability::{InMemoryLedger, Observability};
use sietch_state::{Expected, Key, State};
use sietch_tools::{LocalMachine, Tools};

struct World {
    model: Arc<ScriptedModel>,
    ledger: Arc<InMemoryLedger>,
    agent: FreeAgent,
    sessions: Sessions,
}

async fn world(model: ScriptedModel, guardrails: Guardrails) -> anyhow::Result<World> {
    world_in(State::start(), model, guardrails).await
}

/// A world whose sessions are kept in `state`.
async fn world_in(
    state: State,
    model: ScriptedModel,
    guardrails: Guardrails,
) -> anyhow::Result<World> {
    let model = Arc::new(model);
    let ledger = Arc::new(InMemoryLedger::default());
    let imported = [
        (AgentId::Liet, "I am Liet."),
        (AgentId::Duncan, "I am Duncan."),
    ];
    let identity = test_support::identity(&imported, &[]).await?;
    let clock = Arc::new(FixedClock::at(Timestamp::from_unix_millis(0)));
    let agent = FreeAgent::new(
        Context::new(identity),
        model.clone(),
        Arc::new(InMemoryHistory::default()),
        Observability::new(test_support::prices()?, ledger.clone()),
        clock.clone(),
    )
    .with_tools(Tools::new(Arc::new(LocalMachine), guardrails));
    let sessions = Sessions::new(state, agent.clone(), clock);
    Ok(World {
        model,
        ledger,
        agent,
        sessions,
    })
}

fn no_rules() -> anyhow::Result<Guardrails> {
    Ok(Guardrails::from_json(r#"{"rules": []}"#)?)
}

/// A call that read `input_tokens` million input tokens, reasoning `reasoning`.
fn finished(input_tokens: u64, reasoning: &str) -> anyhow::Result<ModelEvent> {
    Ok(ModelEvent::Finished(CallReport {
        model: test_support::model_id()?,
        usage: Usage {
            input_tokens: input_tokens * 1_000_000,
            ..Usage::default()
        },
        reasoning: reasoning.into(),
    }))
}

fn call(id: &str, name: &str, input: &serde_json::Value) -> ToolCall {
    ToolCall {
        id: id.into(),
        name: name.into(),
        input: input.to_string(),
    }
}

fn says(text: &str) -> anyhow::Result<Vec<Result<ModelEvent, sietch_model::ModelError>>> {
    Ok(vec![
        Ok(ModelEvent::Text(text.into())),
        Ok(finished(0, "")?),
    ])
}

fn uses(call: ToolCall) -> anyhow::Result<Vec<Result<ModelEvent, sietch_model::ModelError>>> {
    Ok(vec![Ok(ModelEvent::ToolCall(call)), Ok(finished(0, "")?)])
}

async fn open(
    world: &World,
    agent: AgentId,
    objective: &str,
    project: &Path,
) -> anyhow::Result<SessionId> {
    Ok(world
        .sessions
        .open(
            agent,
            Objective::parse(objective)?,
            project.to_owned(),
            Opener::Pedro,
        )
        .await?)
}

async fn turn(world: &World, id: SessionId, text: &str) -> anyhow::Result<Vec<AnswerEvent>> {
    let turn = world.sessions.turn(id, Query::parse(text)?).await?;
    Ok(turn.try_collect().await?)
}

fn tool_outcomes(events: &[AnswerEvent]) -> Vec<ToolOutcome> {
    events
        .iter()
        .filter_map(|event| match event {
            AnswerEvent::Tool { outcome, .. } => Some(outcome.clone()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn an_agent_holds_several_open_sessions_each_with_its_objective() -> anyhow::Result<()> {
    let world = world(ScriptedModel::new(), no_rules()?).await?;

    let first = open(
        &world,
        AgentId::Liet,
        "Close ticket 08",
        Path::new("/work/sietch"),
    )
    .await?;
    let second = open(
        &world,
        AgentId::Liet,
        "Read the ADRs",
        Path::new("/work/notes"),
    )
    .await?;

    let open = world.sessions.list()?;
    let listed: Vec<_> = open
        .iter()
        .map(|session| (session.id, session.agent, session.objective.text()))
        .collect();
    assert_eq!(listed.len(), 2);
    assert!(listed.contains(&(first, AgentId::Liet, "Close ticket 08")));
    assert!(listed.contains(&(second, AgentId::Liet, "Read the ADRs")));
    assert!(open.iter().all(|session| session.stage == Stage::Working));
    Ok(())
}

#[tokio::test]
async fn a_session_needs_an_objective_and_a_project_root() -> anyhow::Result<()> {
    let world = world(ScriptedModel::new(), no_rules()?).await?;

    assert!(matches!(
        Objective::parse("  "),
        Err(SessionError::BlankObjective)
    ));
    for project in ["work", "/", "/work/../etc"] {
        let opened = world
            .sessions
            .open(
                AgentId::Liet,
                Objective::parse("x")?,
                project.into(),
                Opener::Pedro,
            )
            .await;
        assert!(
            matches!(opened, Err(SessionError::NotAProject(_))),
            "{project}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn sessions_run_their_turns_at_once_but_each_one_turn_at_a_time() -> anyhow::Result<()> {
    let model = ScriptedModel::new()
        .reply(says("one")?)
        .reply(says("two")?)
        .reply(says("three")?);
    let world = world(model, no_rules()?).await?;
    let first = open(&world, AgentId::Liet, "First", Path::new("/work/a")).await?;
    let second = open(&world, AgentId::Liet, "Second", Path::new("/work/b")).await?;

    let running = world.sessions.turn(first, Query::parse("go")?).await?;
    let again = world.sessions.turn(first, Query::parse("go")?).await;
    let other = world.sessions.turn(second, Query::parse("go")?).await?;

    assert!(matches!(again, Err(SessionError::Busy(id)) if id == first));
    let (running, other): (Vec<_>, Vec<_>) =
        futures::try_join!(running.try_collect(), other.try_collect())?;
    assert!(running.contains(&AnswerEvent::Text("one".into())));
    assert!(other.contains(&AnswerEvent::Text("two".into())));
    assert!(
        turn(&world, first, "again")
            .await?
            .contains(&AnswerEvent::Done)
    );
    Ok(())
}

#[tokio::test]
async fn a_session_carries_its_conversation_and_objective_between_turns() -> anyhow::Result<()> {
    let model = ScriptedModel::new()
        .reply(says("Started.")?)
        .reply(says("Went on.")?);
    let world = world(model, no_rules()?).await?;
    let id = open(
        &world,
        AgentId::Liet,
        "Close ticket 08",
        Path::new("/work/a"),
    )
    .await?;

    turn(&world, id, "Begin.").await?;
    turn(&world, id, "Go on.").await?;

    let requests = world.model.requests();
    assert!(requests[1].system().is_some_and(
        |system| system.starts_with("I am Liet.") && system.contains("Close ticket 08")
    ));
    let texts: Vec<_> = requests[1]
        .messages()
        .iter()
        .map(|message| match message {
            Message::User(text) => text.clone(),
            Message::Assistant(turn) => turn.text.clone(),
            Message::ToolResults(_) => String::new(),
        })
        .collect();
    assert_eq!(texts, ["Begin.", "Started.", "Go on."]);
    Ok(())
}

#[tokio::test]
async fn tool_results_are_pruned_once_the_turn_is_answered() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let project = dir.path().canonicalize()?;
    let file = project.join("notes.md");
    std::fs::write(&file, "remember the spice")?;
    let model = ScriptedModel::new()
        .reply(uses(call("toolu_1", "read", &json!({"path": file})))?)
        .reply(says("The notes say to remember the spice.")?)
        .reply(says("Yes.")?);
    let rules = json!({"rules": [{"effect": "allow", "actions": ["read"], "under": project}]});
    let world = world(model, Guardrails::from_json(&rules.to_string())?).await?;
    let id = open(&world, AgentId::Liet, "Read the notes", &project).await?;

    turn(&world, id, "Read them.").await?;
    turn(&world, id, "Sure?").await?;

    let requests = world.model.requests();
    let result = |index: usize| {
        requests[index]
            .messages()
            .iter()
            .find_map(|message| match message {
                Message::ToolResults(results) => results.first().cloned(),
                _ => None,
            })
    };
    let during = result(1).map(|result| result.content);
    let after = result(2);
    assert_eq!(during.as_deref(), Some("1\tremember the spice"));
    let after = after.ok_or_else(|| anyhow::anyhow!("the result should stay, pruned"))?;
    assert_eq!(after.call_id, "toolu_1");
    assert!(!after.content.contains("spice"));
    Ok(())
}

#[tokio::test]
async fn only_the_project_rules_of_the_session_project_apply() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let (ours, theirs) = (root.join("ours"), root.join("theirs"));
    std::fs::create_dir_all(&ours)?;
    std::fs::create_dir_all(&theirs)?;
    let theirs_file = theirs.join("plan.md");
    std::fs::write(&theirs_file, "their plan")?;
    let allow_theirs: ProjectRule = serde_json::from_value(json!({
        "project": theirs,
        "rule": {"effect": "allow", "actions": ["read"]}
    }))?;
    let guardrails = no_rules()?.with_projects(vec![allow_theirs]);
    let read = || call("toolu_1", "read", &json!({"path": theirs_file}));
    let model = ScriptedModel::new()
        .reply(uses(read())?)
        .reply(says("no")?)
        .reply(uses(read())?)
        .reply(says("yes")?);
    let world = world(model, guardrails).await?;
    let in_ours = open(&world, AgentId::Liet, "Ours", &ours).await?;
    let in_theirs = open(&world, AgentId::Liet, "Theirs", &theirs).await?;

    let from_ours = tool_outcomes(&turn(&world, in_ours, "Read their plan.").await?);
    let from_theirs = tool_outcomes(&turn(&world, in_theirs, "Read your plan.").await?);

    assert!(matches!(&from_ours[..], [ToolOutcome::Refused(_)]));
    assert_eq!(from_theirs, [ToolOutcome::Ran]);
    Ok(())
}

#[tokio::test]
async fn the_session_closes_only_when_whoever_opened_it_confirms() -> anyhow::Result<()> {
    let propose = call(
        "toolu_1",
        "propose_end",
        &json!({"summary": "Ticket 08 is closed."}),
    );
    let model = ScriptedModel::new()
        .reply(uses(propose)?)
        .reply(says("Done, waiting for you.")?);
    let world = world(model, no_rules()?).await?;
    let id = open(
        &world,
        AgentId::Liet,
        "Close ticket 08",
        Path::new("/work/a"),
    )
    .await?;

    let early = world.sessions.confirm_end(id, Opener::Pedro).await;
    let events = turn(&world, id, "Finish it.").await?;
    let by_other = world.sessions.confirm_end(id, Opener::FreeAgent).await;
    let proposed = world.sessions.get(id)?.stage;
    let closed = world.sessions.confirm_end(id, Opener::Pedro).await?;

    assert!(matches!(early, Err(SessionError::EndNotProposed(_))));
    assert_eq!(tool_outcomes(&events), [ToolOutcome::Ran]);
    assert!(matches!(
        by_other,
        Err(SessionError::NotTheOpener {
            opener: Opener::Pedro,
            ..
        })
    ));
    assert_eq!(
        proposed,
        Stage::EndProposed {
            summary: "Ticket 08 is closed.".into()
        }
    );
    assert_eq!(closed.id, id);
    assert_eq!(world.sessions.list()?.len(), 0);
    assert!(matches!(
        world.sessions.get(id),
        Err(SessionError::NotFound(_))
    ));
    Ok(())
}

#[tokio::test]
async fn cost_is_totaled_per_session_and_per_agent() -> anyhow::Result<()> {
    let model = ScriptedModel::new()
        .reply([Ok(ModelEvent::Text("a".into())), Ok(finished(1, "")?)])
        .reply([Ok(ModelEvent::Text("b".into())), Ok(finished(2, "")?)])
        .reply([Ok(ModelEvent::Text("c".into())), Ok(finished(4, "")?)]);
    let world = world(model, no_rules()?).await?;
    let first = open(&world, AgentId::Liet, "First", Path::new("/work/a")).await?;
    let second = open(&world, AgentId::Liet, "Second", Path::new("/work/b")).await?;
    let duncan = open(&world, AgentId::Duncan, "His", Path::new("/work/c")).await?;

    turn(&world, first, "go").await?;
    turn(&world, second, "go").await?;
    turn(&world, duncan, "go").await?;

    let costs: Vec<_> = world
        .ledger
        .records()
        .iter()
        .map(|record| record.cost)
        .collect();
    let recorded: Vec<_> = world
        .ledger
        .records()
        .iter()
        .map(|record| record.session)
        .collect();
    assert_eq!(recorded, [Some(first), Some(second), Some(duncan)]);
    assert_eq!(world.sessions.get(first)?.cost, costs[0]);
    assert_eq!(world.sessions.get(second)?.cost, costs[1]);
    assert_eq!(
        world.sessions.agent_cost(AgentId::Liet)?,
        costs[0].plus(costs[1])
    );
    assert_eq!(world.sessions.agent_cost(AgentId::Duncan)?, costs[2]);
    // A closed session's cost stays in its agent's total.
    world.sessions.propose_end(first, "Done.".into()).await?;
    world.sessions.confirm_end(first, Opener::Pedro).await?;
    assert_eq!(
        world.sessions.agent_cost(AgentId::Liet)?,
        costs[0].plus(costs[1])
    );
    Ok(())
}

#[tokio::test]
async fn the_agent_rereads_its_own_summarized_reasoning() -> anyhow::Result<()> {
    let reread = call("toolu_1", "session_reasoning", &json!({}));
    let model = ScriptedModel::new()
        .reply([
            Ok(ModelEvent::Text("Planned.".into())),
            Ok(finished(0, "The ticket needs a session store.")?),
        ])
        .reply(uses(reread)?)
        .reply(says("I had planned a session store.")?);
    let world = world(model, no_rules()?).await?;
    let id = open(&world, AgentId::Liet, "Plan", Path::new("/work/a")).await?;

    turn(&world, id, "Plan it.").await?;
    turn(&world, id, "What did you plan?").await?;

    let requests = world.model.requests();
    let told = requests[2]
        .messages()
        .last()
        .and_then(|message| match message {
            Message::ToolResults(results) => results.first().map(|result| result.content.clone()),
            _ => None,
        });
    assert_eq!(told.as_deref(), Some("The ticket needs a session store."));
    assert_eq!(
        world.sessions.get(id)?.reasoning[0],
        "The ticket needs a session store."
    );
    Ok(())
}

fn free_agent_setting(world: &World) -> Setting {
    Setting {
        tools: Some(Arc::new(FreeAgentSessionTools::new(world.sessions.clone()))),
        ..Setting::default()
    }
}

async fn ask_free_agent(world: &World, agent: AgentId) -> anyhow::Result<Vec<AnswerEvent>> {
    let answer = world
        .agent
        .query_in(
            agent,
            Query::parse("See to the sessions.")?,
            free_agent_setting(world),
        )
        .await?;
    Ok(answer.try_collect().await?)
}

#[tokio::test]
async fn the_free_agent_opens_a_session_that_starts_working() -> anyhow::Result<()> {
    let open_it = call(
        "toolu_1",
        "open_session",
        &json!({"objective": "Tidy the notes", "project": "/work/notes"}),
    );
    // The free agent's answer and the session's first turn read the same reply, in either order.
    let model = ScriptedModel::new()
        .reply(uses(open_it)?)
        .reply(says("ok")?)
        .reply(says("ok")?);
    let world = world(model, no_rules()?).await?;

    let events = ask_free_agent(&world, AgentId::Liet).await?;
    let session = world
        .sessions
        .list()?
        .pop()
        .ok_or_else(|| anyhow::anyhow!("the free agent should have opened a session"))?;
    // The session's first turn runs in the background: let it finish, without sleeping.
    let mut worked = false;
    for _ in 0..10_000 {
        worked = !world.sessions.get(session.id)?.conversation.is_empty();
        if worked {
            break;
        }
        tokio::task::yield_now().await;
    }

    assert_eq!(tool_outcomes(&events), [ToolOutcome::Ran]);
    assert_eq!(session.agent, AgentId::Liet);
    assert_eq!(session.opened_by, Opener::FreeAgent);
    assert_eq!(session.objective.text(), "Tidy the notes");
    assert!(worked, "the session should have taken its first turn");
    Ok(())
}

#[tokio::test]
async fn only_the_agents_own_free_agent_confirms_the_end_of_what_it_opened() -> anyhow::Result<()> {
    let state = State::start();
    let before = world_in(state.clone(), ScriptedModel::new(), no_rules()?).await?;
    let id = before
        .sessions
        .open(
            AgentId::Liet,
            Objective::parse("Tidy the notes")?,
            "/work/notes".into(),
            Opener::FreeAgent,
        )
        .await?;
    before.sessions.propose_end(id, "Tidied.".into()).await?;
    let confirm = || {
        call(
            "toolu_1",
            "confirm_session_end",
            &json!({"session": id.to_string()}),
        )
    };
    let model = ScriptedModel::new()
        .reply(uses(confirm())?)
        .reply(says("not mine")?)
        .reply(uses(confirm())?)
        .reply(says("closed")?);
    let world = world_in(state, model, no_rules()?).await?;

    let by_pedro = world.sessions.confirm_end(id, Opener::Pedro).await;
    let by_duncan = tool_outcomes(&ask_free_agent(&world, AgentId::Duncan).await?);
    let still_open = world.sessions.get(id).is_ok();
    let by_liet = tool_outcomes(&ask_free_agent(&world, AgentId::Liet).await?);

    assert!(matches!(by_pedro, Err(SessionError::NotTheOpener { .. })));
    assert_eq!(by_duncan, [ToolOutcome::Failed]);
    assert!(still_open);
    assert_eq!(by_liet, [ToolOutcome::Ran]);
    assert_eq!(world.sessions.list()?.len(), 0);
    Ok(())
}

#[tokio::test]
async fn a_turn_whose_session_cannot_be_kept_still_runs_to_its_end() -> anyhow::Result<()> {
    let state = State::start();
    let world = world_in(
        state.clone(),
        ScriptedModel::new().reply(says("ok")?),
        no_rules()?,
    )
    .await?;
    let id = open(&world, AgentId::Liet, "Vanish", Path::new("/work/a")).await?;

    let mut turn = world.sessions.turn(id, Query::parse("go")?).await?;
    let first = turn.next().await;
    // The session leaves the state mid-turn: nothing the turn does can be kept any more.
    state
        .delete(&Key::parse(&format!("sessions/{id}"))?, Expected::Any)
        .await?;
    let rest: Vec<_> = turn.collect().await;

    assert!(matches!(first, Some(Ok(AnswerEvent::Text(_)))));
    let (last, before) = rest
        .split_last()
        .ok_or_else(|| anyhow::anyhow!("the turn should go on"))?;
    assert!(matches!(before.last(), Some(Ok(AnswerEvent::Done))));
    assert!(matches!(last, Err(SessionError::NotFound(_))));
    Ok(())
}
