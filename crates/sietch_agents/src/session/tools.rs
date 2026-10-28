//! The tools sessions bring to a turn: the session's own, for the agent working in it, and the
//! free agent's, to open, list and close sessions.

use std::path::PathBuf;

use futures::future::{BoxFuture, FutureExt as _};
use serde::Deserialize;
use serde_json::json;
use sietch_common::{AgentId, SessionId, error_chain};
use sietch_model::{ToolCall, ToolResult, ToolSpec};

use super::{Objective, Opener, SessionError, Sessions, Stage};
use crate::TurnTools;

/// The tools of the agent working in one session.
#[derive(Debug)]
pub(super) struct SessionTools {
    sessions: Sessions,
    id: SessionId,
}

impl SessionTools {
    pub(super) const fn new(sessions: Sessions, id: SessionId) -> Self {
        Self { sessions, id }
    }

    async fn propose_end(&self, input: &str) -> Result<String, String> {
        let input: ProposeEndInput =
            serde_json::from_str(input).map_err(|error| error.to_string())?;
        if input.summary.trim().is_empty() {
            return Err("the summary is blank".into());
        }
        self.sessions
            .propose_end(self.id, input.summary)
            .await
            .map_err(|error| error_chain(&error))?;
        let opener = self
            .sessions
            .get(self.id)
            .map_err(|error| error_chain(&error))?
            .opened_by;
        Ok(format!("proposed; the session ends when {opener} confirms"))
    }

    fn reasoning(&self, input: &str) -> Result<String, String> {
        no_input(input)?;
        let session = self
            .sessions
            .get(self.id)
            .map_err(|error| error_chain(&error))?;
        let reasoning = session
            .reasoning
            .iter()
            .filter(|text| !text.trim().is_empty())
            .cloned()
            .collect::<Vec<_>>();
        if reasoning.is_empty() {
            return Ok("no summarized reasoning in this session yet".into());
        }
        Ok(reasoning.join("\n\n---\n\n"))
    }
}

impl TurnTools for SessionTools {
    fn specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec {
                name: "propose_end".into(),
                description: "Propose that the session's objective is accomplished, with a summary of what was done. The session ends only when whoever opened it confirms.".into(),
                input_schema: schema(&json!({"summary": {"type": "string"}}), &["summary"]),
            },
            ToolSpec {
                name: "session_reasoning".into(),
                description: "Reread your summarized reasoning in this session, oldest first.".into(),
                input_schema: schema(&json!({}), &[]),
            },
        ]
    }

    fn handles(&self, name: &str) -> bool {
        matches!(name, "propose_end" | "session_reasoning")
    }

    fn run<'a>(&'a self, _agent: AgentId, call: &'a ToolCall) -> BoxFuture<'a, ToolResult> {
        async move {
            let outcome = match call.name.as_str() {
                "propose_end" => self.propose_end(&call.input).await,
                "session_reasoning" => self.reasoning(&call.input),
                other => Err(format!("there is no session tool named {other}")),
            };
            result(call, outcome)
        }
        .boxed()
    }
}

/// The free agent's tools over its agent's sessions: open one, list the open ones, and confirm
/// the end of one it opened.
#[derive(Debug, Clone)]
pub struct FreeAgentSessionTools {
    sessions: Sessions,
}

impl FreeAgentSessionTools {
    /// The tools over `sessions`.
    #[must_use]
    pub const fn new(sessions: Sessions) -> Self {
        Self { sessions }
    }

    async fn open(&self, agent: AgentId, input: &str) -> Result<String, String> {
        let input: OpenInput = serde_json::from_str(input).map_err(|error| error.to_string())?;
        let objective = Objective::parse(input.objective).map_err(|error| error.to_string())?;
        let id = self
            .sessions
            .open(agent, objective.clone(), input.project, Opener::FreeAgent)
            .await
            .map_err(|error| error_chain(&error))?;
        self.sessions.start(id, &objective);
        Ok(format!(
            "opened session {id}; it is working toward its objective, and you confirm its end"
        ))
    }

    fn list(&self, input: &str) -> Result<String, String> {
        no_input(input)?;
        let open = self.sessions.list().map_err(|error| error_chain(&error))?;
        if open.is_empty() {
            return Ok("no session is open".into());
        }
        Ok(open
            .iter()
            .map(|session| {
                let stage = match &session.stage {
                    Stage::Working => "working".to_owned(),
                    Stage::EndProposed { summary } => format!("end proposed: {summary}"),
                };
                format!(
                    "{id} · {agent} · {project} · opened by {opener} · {stage}\n  objective: {objective}",
                    id = session.id,
                    agent = session.agent,
                    project = session.project.display(),
                    opener = session.opened_by,
                    objective = session.objective.text(),
                )
            })
            .collect::<Vec<_>>()
            .join("\n"))
    }

    async fn confirm(&self, agent: AgentId, input: &str) -> Result<String, String> {
        let input: ConfirmInput = serde_json::from_str(input).map_err(|error| error.to_string())?;
        let id = SessionId::parse(&input.session).map_err(|error| error.to_string())?;
        let session = self.sessions.get(id).map_err(|error| error_chain(&error))?;
        // A free agent speaks only for its own agent's sessions.
        if session.agent != agent {
            return Err(SessionError::NotTheOpener {
                id,
                opener: session.opened_by,
            }
            .to_string());
        }
        let closed = self
            .sessions
            .confirm_end(id, Opener::FreeAgent)
            .await
            .map_err(|error| error_chain(&error))?;
        Ok(format!("closed session {id}; it cost {}", closed.cost))
    }
}

impl TurnTools for FreeAgentSessionTools {
    fn specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec {
                name: "open_session".into(),
                description: "Open a session of your own toward an objective, working in a project (an absolute path). It starts working at once; you confirm its end when it proposes it.".into(),
                input_schema: schema(
                    &json!({"objective": {"type": "string"}, "project": {"type": "string"}}),
                    &["objective", "project"],
                ),
            },
            ToolSpec {
                name: "list_sessions".into(),
                description: "List the open sessions of every agent, with the objective and where each one stands.".into(),
                input_schema: schema(&json!({}), &[]),
            },
            ToolSpec {
                name: "confirm_session_end".into(),
                description: "Confirm the end of a session you opened whose agent proposed it; the session closes.".into(),
                input_schema: schema(&json!({"session": {"type": "string"}}), &["session"]),
            },
        ]
    }

    fn handles(&self, name: &str) -> bool {
        matches!(
            name,
            "open_session" | "list_sessions" | "confirm_session_end"
        )
    }

    fn run<'a>(&'a self, agent: AgentId, call: &'a ToolCall) -> BoxFuture<'a, ToolResult> {
        async move {
            let outcome = match call.name.as_str() {
                "open_session" => self.open(agent, &call.input).await,
                "list_sessions" => self.list(&call.input),
                "confirm_session_end" => self.confirm(agent, &call.input).await,
                other => Err(format!("there is no session tool named {other}")),
            };
            result(call, outcome)
        }
        .boxed()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposeEndInput {
    summary: String,
}

/// Check that a tool taking no input was given none.
fn no_input(input: &str) -> Result<(), String> {
    let given: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(input).map_err(|error| error.to_string())?;
    given.keys().next().map_or(Ok(()), |field| {
        Err(format!("unknown field `{field}`: this tool takes no input"))
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenInput {
    objective: String,
    project: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfirmInput {
    session: String,
}

fn schema(properties: &serde_json::Value, required: &[&str]) -> String {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
    .to_string()
}

fn result(call: &ToolCall, outcome: Result<String, String>) -> ToolResult {
    let (content, is_error) = match outcome {
        Ok(content) => (content, false),
        Err(content) => (content, true),
    };
    ToolResult {
        call_id: call.id.clone(),
        name: call.name.clone(),
        content,
        is_error,
    }
}
