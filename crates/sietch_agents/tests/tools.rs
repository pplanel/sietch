//! The free agent with the base tools and the guardrails hook, through its interface: a scripted
//! model calls tools, the guardrails judge each call, and the results go back to the model.

use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use futures::{StreamExt as _, TryStreamExt as _, future::BoxFuture};
use serde_json::json;
use sietch_agents::{AnswerEvent, FreeAgent, Hook, Query, ToolOutcome, Verdict};
use sietch_common::{AgentId, FixedClock, Timestamp};
use sietch_context::Context;
use sietch_guardrails::Guardrails;
use sietch_history::{HistoryEvent, InMemoryHistory};
use sietch_model::{CallReport, Message, ModelEvent, ScriptedModel, ToolCall, ToolResult, Usage};
use sietch_observability::{InMemoryLedger, Observability};
use sietch_tools::{
    CommandOutput, DirEntry, InMemorySystem, LocalMachine, LocalSystem, SearchMatch, Tools,
};

struct World {
    model: Arc<ScriptedModel>,
    history: Arc<InMemoryHistory>,
    ledger: Arc<InMemoryLedger>,
    agent: FreeAgent,
}

async fn world(model: ScriptedModel, guardrails: &str) -> anyhow::Result<World> {
    let model = Arc::new(model);
    let history = Arc::new(InMemoryHistory::default());
    let ledger = Arc::new(InMemoryLedger::default());
    let identity = test_support::identity(&[(AgentId::Liet, "I am Liet.")], &[]).await?;
    let agent = FreeAgent::new(
        Context::new(identity),
        model.clone(),
        history.clone(),
        Observability::new(test_support::prices()?, ledger.clone()),
        Arc::new(FixedClock::at(Timestamp::from_unix_millis(0))),
    )
    .with_tools(Tools::new(
        Arc::new(LocalMachine),
        Guardrails::from_json(guardrails)?,
    ));
    Ok(World {
        model,
        history,
        ledger,
        agent,
    })
}

fn finished() -> anyhow::Result<ModelEvent> {
    Ok(ModelEvent::Finished(CallReport {
        model: test_support::model_id()?,
        usage: Usage::default(),
        reasoning: String::new(),
    }))
}

fn call(id: &str, name: &str, input: &serde_json::Value) -> ToolCall {
    ToolCall {
        id: id.into(),
        name: name.into(),
        input: input.to_string(),
    }
}

/// A model that calls `calls` in its first reply, then answers "done".
fn calling(calls: Vec<ToolCall>) -> anyhow::Result<ScriptedModel> {
    let first = calls
        .into_iter()
        .map(|call| Ok(ModelEvent::ToolCall(call)))
        .chain([Ok(finished()?)])
        .collect::<Vec<_>>();
    Ok(ScriptedModel::new()
        .reply(first)
        .reply([Ok(ModelEvent::Text("done".into())), Ok(finished()?)]))
}

fn allow_under(dir: &Path) -> String {
    let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_owned());
    json!({"rules": [
        {"effect": "allow", "actions": ["read", "list", "search"], "under": dir},
        {"effect": "deny", "actions": ["write"], "reason": "no writing today"}
    ]})
    .to_string()
}

async fn ask(world: &World) -> anyhow::Result<Vec<AnswerEvent>> {
    let answer = world
        .agent
        .query(AgentId::Liet, Query::parse("Look at the notes.")?)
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
async fn an_allowed_tool_runs_and_its_result_goes_back_to_the_model() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("notes.md");
    std::fs::write(&file, "remember the spice")?;
    let read = call("toolu_1", "read", &json!({"path": file}));
    let world = world(calling(vec![read.clone()])?, &allow_under(dir.path())).await?;

    let events = ask(&world).await?;

    assert_eq!(
        events,
        [
            AnswerEvent::Tool {
                name: "read".into(),
                outcome: ToolOutcome::Ran
            },
            AnswerEvent::Text("done".into()),
            AnswerEvent::Done,
        ]
    );
    let requests = world.model.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].tools().len(), 6);
    let Some(Message::ToolResults(results)) = requests[1].messages().last() else {
        anyhow::bail!("the second call should end with the tool results");
    };
    assert_eq!(
        results,
        &[ToolResult {
            call_id: "toolu_1".into(),
            name: "read".into(),
            content: "1\tremember the spice".into(),
            is_error: false,
        }]
    );
    assert!(matches!(
        requests[1].messages().get(1),
        Some(Message::Assistant(turn)) if turn.tool_calls == [read]
    ));
    assert_eq!(world.ledger.records().len(), 2);
    assert!(world.history.entries().iter().any(|entry| matches!(
        &entry.event,
        HistoryEvent::UsedTool { name, is_error: false, .. } if name == "read"
    )));
    Ok(())
}

#[tokio::test]
async fn a_denied_or_unasked_action_never_runs_and_the_model_is_told_why() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let written = dir.path().join("out.md");
    let outside = "/etc/hosts";
    let world = world(
        calling(vec![
            call(
                "toolu_1",
                "write",
                &json!({"path": written, "content": "x"}),
            ),
            call("toolu_2", "read", &json!({"path": outside})),
        ])?,
        &allow_under(dir.path()),
    )
    .await?;

    let events = ask(&world).await?;

    assert!(matches!(
        &events[0],
        AnswerEvent::Tool { name, outcome: ToolOutcome::Refused(reason) }
            if name == "write" && reason.contains("no writing today")
    ));
    assert!(matches!(
        &events[1],
        AnswerEvent::Tool { name, outcome: ToolOutcome::Refused(reason) }
            if name == "read" && reason.contains("Pedro's approval")
    ));
    assert!(!written.exists());
    let requests = world.model.requests();
    let Some(Message::ToolResults(results)) = requests[1].messages().last() else {
        anyhow::bail!("the second call should end with the tool results");
    };
    assert!(results.iter().all(|result| result.is_error));
    Ok(())
}

#[tokio::test]
async fn a_model_that_never_stops_calling_tools_is_cut_off() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let list = || call("toolu", "list", &json!({"path": dir.path()}));
    let mut model = ScriptedModel::new();
    for _ in 0..40 {
        model = model.reply([Ok(ModelEvent::ToolCall(list())), Ok(finished()?)]);
    }
    let world = world(model, &allow_under(dir.path())).await?;

    let answer = world
        .agent
        .query(AgentId::Liet, Query::parse("Loop.")?)
        .await?;
    let items: Vec<_> = answer.collect().await;

    assert!(matches!(items.last(), Some(Err(_))));
    // Every call made is reported with its cost, the last one included, before the error.
    let calls = items
        .iter()
        .filter(|item| matches!(item, Ok(AnswerEvent::Call { .. })))
        .count();
    assert_eq!(calls, 32);
    assert_eq!(world.model.requests().len(), 32);
    assert!(matches!(
        world.history.entries().last().map(|entry| &entry.event),
        Some(HistoryEvent::Failed { .. })
    ));
    Ok(())
}

/// A hook that records each point it is called at and refuses tools named "forbidden".
#[derive(Debug, Default)]
struct Recording(std::sync::Mutex<Vec<String>>);

impl Recording {
    fn push(&self, point: String) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(point);
    }

    fn points(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl Hook for Recording {
    fn before_turn(&self, _agent: AgentId) -> BoxFuture<'_, ()> {
        self.push("before turn".into());
        Box::pin(async {})
    }

    fn after_turn<'a>(&'a self, _agent: AgentId, _report: &'a CallReport) -> BoxFuture<'a, ()> {
        self.push("after turn".into());
        Box::pin(async {})
    }

    fn before_tool<'a>(&'a self, _agent: AgentId, call: &'a ToolCall) -> BoxFuture<'a, Verdict> {
        self.push(format!("before {}", call.name));
        Box::pin(async move { Verdict::Proceed })
    }

    fn after_tool<'a>(
        &'a self,
        _agent: AgentId,
        call: &'a ToolCall,
        result: &'a ToolResult,
    ) -> BoxFuture<'a, ()> {
        self.push(format!("after {} error={}", call.name, result.is_error));
        Box::pin(async {})
    }
}

#[tokio::test]
async fn hooks_run_around_each_turn_and_each_tool() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let recording = Arc::new(Recording::default());
    let mut world = world(
        calling(vec![call("toolu_1", "list", &json!({"path": dir.path()}))])?,
        &allow_under(dir.path()),
    )
    .await?;
    world.agent = world.agent.with_hook(recording.clone());

    ask(&world).await?;

    assert_eq!(
        recording.points(),
        [
            "before turn",
            "after turn",
            "before list",
            "after list error=false",
            "before turn",
            "after turn"
        ]
    );
    Ok(())
}

#[tokio::test]
async fn an_action_left_to_pedro_waits_for_his_yes_then_runs() -> anyhow::Result<()> {
    use sietch_approvals::{ApprovalId, Approvals, InMemoryNotifier};
    use sietch_state::State;

    let dir = tempfile::tempdir()?;
    let written = dir.path().join("out.md");
    let base = json!({"rules": [
        {"effect": "allow", "actions": ["list"], "under": dir.path().canonicalize()?},
        {"effect": "ask", "actions": ["write"], "reason": "writing needs Pedro"}
    ]})
    .to_string();
    let mut world = world(
        calling(vec![
            call(
                "toolu_1",
                "write",
                &json!({"path": written, "content": "x"}),
            ),
            call("toolu_2", "list", &json!({"path": dir.path()})),
        ])?,
        &base,
    )
    .await?;
    let notifier = Arc::new(InMemoryNotifier::default());
    let approvals = Approvals::new(
        State::start(),
        notifier.clone(),
        Arc::new(FixedClock::at(Timestamp::from_unix_millis(0))),
        Duration::from_secs(60),
    );
    world.agent = world.agent.with_approvals(approvals.clone());

    let pedro = tokio::spawn(async move {
        loop {
            if let Some(approval) = approvals.pending()?.first() {
                let id = ApprovalId::parse(&approval.id.to_string())?;
                approvals.answer(id, true, None).await?;
                return anyhow::Ok(());
            }
            tokio::task::yield_now().await;
        }
    });
    let events = ask(&world).await?;
    pedro.await??;

    assert!(events.contains(&AnswerEvent::Tool {
        name: "write".into(),
        outcome: ToolOutcome::Ran
    }));
    assert!(events.contains(&AnswerEvent::Tool {
        name: "list".into(),
        outcome: ToolOutcome::Ran
    }));
    assert_eq!(std::fs::read_to_string(&written)?, "x");
    assert_eq!(notifier.sent()[0].why, "writing needs Pedro");
    assert!(notifier.sent()[0].what.starts_with("write /"));
    assert!(
        !notifier.sent()[0].what.contains("\"content\""),
        "no content is shown"
    );
    Ok(())
}

#[tokio::test]
async fn the_calls_of_one_turn_run_in_order() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let file = root.join("plan.md");
    let rules = json!({"rules": [
        {"effect": "allow", "actions": ["read", "write"], "under": root}
    ]})
    .to_string();
    let recording = Arc::new(Recording::default());
    let mut world = world(
        calling(vec![
            call(
                "toolu_1",
                "write",
                &json!({"path": file, "content": "first"}),
            ),
            call("toolu_2", "read", &json!({"path": file})),
        ])?,
        &rules,
    )
    .await?;
    world.agent = world.agent.with_hook(recording.clone());

    ask(&world).await?;

    let tools: Vec<_> = recording
        .points()
        .into_iter()
        .filter(|point| !point.ends_with("turn"))
        .collect();
    assert_eq!(
        tools,
        [
            "before write",
            "after write error=false",
            "before read",
            "after read error=false"
        ]
    );
    let requests = world.model.requests();
    let Some(Message::ToolResults(results)) = requests[1].messages().last() else {
        anyhow::bail!("the second call should end with the tool results");
    };
    assert_eq!(results[1].content, "1\tfirst");
    Ok(())
}

/// A machine whose paths move: the first path resolved lands in `first`, every later one in
/// `then`, as a symlink swapped between a check and a use would.
#[derive(Debug)]
struct Moving {
    files: InMemorySystem,
    resolved: AtomicUsize,
    first: PathBuf,
    then: PathBuf,
}

impl LocalSystem for Moving {
    fn resolve(&self, _path: &Path) -> BoxFuture<'_, io::Result<PathBuf>> {
        let seen = self.resolved.fetch_add(1, Ordering::SeqCst);
        let path = if seen == 0 { &self.first } else { &self.then };
        Box::pin(std::future::ready(Ok(path.clone())))
    }

    fn read(&self, path: &Path) -> BoxFuture<'_, io::Result<String>> {
        self.files.read(path)
    }

    fn write(&self, path: &Path, content: String) -> BoxFuture<'_, io::Result<()>> {
        self.files.write(path, content)
    }

    fn list(&self, path: &Path) -> BoxFuture<'_, io::Result<Vec<DirEntry>>> {
        self.files.list(path)
    }

    fn search(
        &self,
        root: &Path,
        pattern: &str,
        limit: usize,
    ) -> BoxFuture<'_, io::Result<Vec<SearchMatch>>> {
        self.files.search(root, pattern, limit)
    }

    fn run(
        &self,
        command: &str,
        cwd: &Path,
        timeout: Duration,
    ) -> BoxFuture<'_, io::Result<CommandOutput>> {
        self.files.run(command, cwd, timeout)
    }
}

#[tokio::test]
async fn a_call_runs_on_the_path_it_was_judged_on() -> anyhow::Result<()> {
    let system = Arc::new(Moving {
        files: InMemorySystem::default(),
        resolved: AtomicUsize::new(0),
        first: "/w/notes.md".into(),
        then: "/etc/hosts".into(),
    });
    let rules = json!({"rules": [
        {"effect": "deny", "actions": ["write"], "under": "/etc", "reason": "not the system"},
        {"effect": "allow", "actions": ["write"], "under": "/w"}
    ]})
    .to_string();
    let mut world = world(
        calling(vec![call(
            "toolu_1",
            "write",
            &json!({"path": "/w/notes.md", "content": "x"}),
        )])?,
        &rules,
    )
    .await?;
    world.agent = world
        .agent
        .with_tools(Tools::new(system.clone(), Guardrails::from_json(&rules)?));

    let events = ask(&world).await?;

    assert_eq!(
        events[0],
        AnswerEvent::Tool {
            name: "write".into(),
            outcome: ToolOutcome::Ran
        }
    );
    assert_eq!(system.files.file("/w/notes.md").as_deref(), Some("x"));
    assert_eq!(system.files.file("/etc/hosts"), None);
    Ok(())
}
