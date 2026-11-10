//! What the demo daemon starts with: a degraded service, sessions in each stage, approvals in each
//! status, rules (one of them from a persistent approval), and a turn like a real session's.

use std::path::{Path, PathBuf};

use sietch_common::{AgentId, ModelId, QueryId, SessionId, Timestamp, ToolCall, Usage};
use sietch_guardrails::Action;
use sietch_observability::CallRecord;

use super::{Ask, CONTEXT_WINDOW, DEFAULT_REFUSAL, Step, all_up, approval_id, cost};
use crate::client::{
    ActionKind, AgentRule, Approval, ApprovalKind, ApprovalStatus, ApprovalView, Effect,
    GuardrailsView, Health, Opener, Outcome, Rule, SessionView, Stage, Status, TurnEvent,
};

fn iroh() -> PathBuf {
    PathBuf::from("/Users/pedro/src/iroh-ping")
}

fn sietch() -> PathBuf {
    PathBuf::from("/Users/pedro/src/sietch")
}

fn notes() -> PathBuf {
    sietch().join("NOTES.md")
}

const fn ago(now: Timestamp, minutes: u64) -> Timestamp {
    Timestamp::from_unix_millis(now.unix_millis().saturating_sub(minutes * 60_000))
}

/// The approval of Duncan's write of `NOTES.md`, which was persistent.
const NOTES_APPROVAL: u64 = 2;

fn rule(effect: Effect, actions: &[ActionKind], under: Option<&str>, reason: Option<&str>) -> Rule {
    Rule {
        effect,
        actions: actions.to_vec(),
        under: under.map(PathBuf::from),
        command: None,
        reason: reason.map(str::to_owned),
    }
}

pub(super) fn health() -> Health {
    let mut services = all_up();
    if let Some(guardrails) = services.iter_mut().find(|s| s.name == "guardrails") {
        guardrails.status = Status::Degraded;
        guardrails.reason = Some("the replica could not be synced".to_owned());
    }
    Health::of(services)
}

pub(super) fn guardrails() -> GuardrailsView {
    GuardrailsView {
        rules: vec![
            rule(
                Effect::Deny,
                &[ActionKind::Read, ActionKind::Write, ActionKind::Run],
                Some("/Users/pedro/.ssh"),
                Some("private keys"),
            ),
            rule(
                Effect::Allow,
                &[ActionKind::Read, ActionKind::List, ActionKind::Search],
                None,
                None,
            ),
            rule(
                Effect::Ask,
                &[ActionKind::Write, ActionKind::Run],
                None,
                None,
            ),
        ],
        projects: Vec::new(),
        agents: vec![AgentRule {
            agent: AgentId::Duncan,
            rule: Rule {
                effect: Effect::Allow,
                actions: vec![ActionKind::Write],
                under: Some(notes()),
                command: None,
                reason: Some("approved as persistent: write NOTES.md".to_owned()),
            },
            approval: approval_id(NOTES_APPROVAL),
        }],
    }
}

pub(super) fn sessions(now: Timestamp) -> Vec<SessionView> {
    vec![
        SessionView {
            id: SessionId::random(),
            agent: AgentId::Duncan,
            objective: "review the failover ticket".to_owned(),
            project: sietch(),
            opened_by: Opener::Pedro,
            opened_at: ago(now, 120),
            stage: Stage::EndProposed {
                summary: "Reviewed ticket 15 against ADR 0009; two open questions noted."
                    .to_owned(),
            },
            cost: cost(412_000_000_000).to_string(),
            context_window: Some(CONTEXT_WINDOW),
        },
        SessionView {
            id: SessionId::random(),
            agent: AgentId::Liet,
            objective: "summarize yesterday's history".to_owned(),
            project: sietch(),
            opened_by: Opener::FreeAgent,
            opened_at: ago(now, 90),
            stage: Stage::Working,
            cost: cost(9_000_000_000).to_string(),
            context_window: Some(CONTEXT_WINDOW),
        },
        SessionView {
            id: SessionId::random(),
            agent: AgentId::Liet,
            objective: "learn about iroh".to_owned(),
            project: iroh(),
            opened_by: Opener::Pedro,
            opened_at: ago(now, 37),
            stage: Stage::Working,
            cost: cost(85_000_000_000).to_string(),
            context_window: Some(CONTEXT_WINDOW),
        },
    ]
}

fn queued(
    n: u64,
    kind: ApprovalKind,
    agent: AgentId,
    what: String,
    why: &str,
    asked_at: Timestamp,
    status: ApprovalStatus,
) -> ApprovalView {
    ApprovalView {
        approval: Approval {
            id: approval_id(n),
            kind,
            agent: Some(agent),
            what,
            why: why.to_owned(),
            asked_at,
            status,
        },
        session: None,
        call: None,
    }
}

pub(super) fn approvals(now: Timestamp) -> Vec<ApprovalView> {
    vec![
        queued(
            1,
            ApprovalKind::ProjectRule,
            AgentId::Liet,
            format!("allow `cargo` commands under {}", iroh().display()),
            "proposed after three approvals of `cargo test`",
            ago(now, 8),
            ApprovalStatus::Pending,
        ),
        queued(
            NOTES_APPROVAL,
            ApprovalKind::Action,
            AgentId::Duncan,
            format!("write {}", notes().display()),
            "record the open questions",
            ago(now, 90),
            ApprovalStatus::Approved,
        ),
        queued(
            3,
            ApprovalKind::Action,
            AgentId::Liet,
            format!("shell `rm -rf target` in {}", iroh().display()),
            "free disk space",
            ago(now, 300),
            ApprovalStatus::Expired,
        ),
    ]
}

/// A turn like the one in a real session: it thinks, lists and reads, asks to run the tests,
/// and answers according to what Pedro says.
pub(super) fn turn(session: &SessionView, now: Timestamp) -> Vec<Step> {
    let mut steps = exploration(&session.project);
    steps.push(run_the_tests(session, now));
    steps
}

fn text(text: &str) -> TurnEvent {
    TurnEvent::Text {
        text: text.to_owned(),
    }
}

fn reasoning(text: &str) -> Step {
    Step::Emit(TurnEvent::Reasoning {
        text: text.to_owned(),
    })
}

/// The model's tool call: `input` is the JSON text it gave.
fn started(id: &str, name: &str, input: &str) -> Step {
    Step::Emit(TurnEvent::ToolStarted {
        call: ToolCall {
            id: id.to_owned(),
            name: name.to_owned(),
            input: input.to_owned(),
        },
    })
}

fn ran(call: &str, output: &str, duration_ms: u64) -> Step {
    Step::Emit(TurnEvent::ToolFinished {
        call: call.to_owned(),
        outcome: Outcome::Ran,
        output: output.to_owned(),
        reason: None,
        duration_ms,
    })
}

/// The calls that need no approval: list the project, read its manifest, then reach for the tests.
fn exploration(project: &Path) -> Vec<Step> {
    let list = serde_json::json!({"path": project}).to_string();
    let read = serde_json::json!({"path": project.join("Cargo.toml")}).to_string();
    let shell = serde_json::json!({"command": "cargo test", "cwd": project}).to_string();
    vec![
        reasoning(
            "The objective is to learn about the project. Start with its layout and manifest.",
        ),
        Step::Emit(text("I'll start by exploring the repository.")),
        started("toolu_1", "list", &list),
        ran("toolu_1", "Cargo.toml\nexamples\nsrc", 12),
        started("toolu_2", "read", &read),
        ran(
            "toolu_2",
            "[package]\nname = \"iroh-ping\"\nversion = \"0.1.0\"",
            8,
        ),
        reasoning("The tests will show what the crate promises; running them needs Pedro."),
        started("toolu_3", "shell", &shell),
    ]
}

/// What one model call used, as the ledger records it.
#[allow(clippy::expect_used)] // "claude-opus-5-5" is a valid model id: a constant, not input.
fn the_call(session: &SessionView, now: Timestamp) -> TurnEvent {
    TurnEvent::Call(CallRecord {
        query: QueryId::random(),
        agent: session.agent,
        session: Some(session.id),
        at: now,
        model: ModelId::parse("claude-opus-5-5").expect("a valid model id"),
        usage: Usage {
            input_tokens: 1_200,
            output_tokens: 340,
            cache_read_tokens: 9_000,
            cache_write_tokens: 0,
        },
        cost: cost(85_000_000_000),
        reasoning: "The tests pass, so the crate does what its manifest says.".to_owned(),
    })
}

/// The call that waits for Pedro, and what the turn does with each answer.
fn run_the_tests(session: &SessionView, now: Timestamp) -> Step {
    let project = &session.project;
    let call = the_call(session, now);
    Step::Ask(Ask {
        call: "toolu_3".to_owned(),
        what: format!("shell `cargo test` in {}", project.display()),
        action: Some(Action::Run {
            command: "cargo test".to_owned(),
            cwd: project.clone(),
        }),
        why: "run the test suite to see what the crate promises".to_owned(),
        approved: vec![
            TurnEvent::ToolFinished {
                call: "toolu_3".to_owned(),
                outcome: Outcome::Ran,
                output: "running 3 tests\ntest result: ok. 3 passed; 0 failed".to_owned(),
                reason: None,
                duration_ms: 4_210,
            },
            text("The three tests pass. The crate pings a peer by its public key."),
            call.clone(),
            TurnEvent::Done,
        ],
        refused: vec![
            TurnEvent::ToolFinished {
                call: "toolu_3".to_owned(),
                outcome: Outcome::Refused,
                output: String::new(),
                reason: Some(DEFAULT_REFUSAL.to_owned()),
                duration_ms: 0,
            },
            text(
                "Understood, I won't run the tests. From the manifest alone: it is a small crate.",
            ),
            call,
            TurnEvent::Done,
        ],
    })
}
