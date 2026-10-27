//! The diary tools: an agent writes its diary and searches it, from inside its loop (ADR 0005).

use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;
use sietch_common::{AgentId, Clock, error_chain};
use sietch_identity::{DiaryEntry, Identity};
use sietch_model::{ToolCall, ToolResult, ToolSpec};

/// The most diary entries one search brings back.
const MAX_FOUND: usize = 10;

/// The diary tools of an agent.
#[derive(Debug, Clone)]
pub struct Diary {
    identity: Identity,
    clock: Arc<dyn Clock>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteInput {
    text: String,
    evidence: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchInput {
    query: String,
}

impl Diary {
    /// The diary tools over `identity`, dating entries with `clock`.
    #[must_use]
    pub fn new(identity: Identity, clock: Arc<dyn Clock>) -> Self {
        Self { identity, clock }
    }

    /// The diary tools as offered to the model, always the same.
    #[must_use]
    pub fn specs() -> Vec<ToolSpec> {
        let schema = |properties: serde_json::Value, required: &[&str]| {
            json!({
                "type": "object",
                "properties": properties,
                "required": required,
                "additionalProperties": false,
            })
            .to_string()
        };
        vec![
            ToolSpec {
                name: "write_diary".into(),
                description: "Write an entry in your diary, with the evidence that it happened. It is written in the background; nothing comes back into this conversation.".into(),
                input_schema: schema(
                    json!({"text": {"type": "string"}, "evidence": {"type": "string", "description": "What shows this happened: a quote, a file, an event."}}),
                    &["text", "evidence"],
                ),
            },
            ToolSpec {
                name: "search_diary".into(),
                description: "Find the entries of your diary holding every word of a query, the latest first.".into(),
                input_schema: schema(json!({"query": {"type": "string"}}), &["query"]),
            },
        ]
    }

    /// Whether `name` is one of the diary tools.
    #[must_use]
    pub fn handles(name: &str) -> bool {
        matches!(name, "write_diary" | "search_diary")
    }

    /// Run `call` for `agent`. Writing happens outside the conversation: the result only says it
    /// was taken, and a write that later fails is logged as an operational error.
    pub async fn run(&self, agent: AgentId, call: &ToolCall) -> ToolResult {
        let outcome = match call.name.as_str() {
            "write_diary" => self.write(agent, &call.input),
            "search_diary" => self.search(agent, &call.input).await,
            other => Err(format!("there is no diary tool named {other}")),
        };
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

    fn write(&self, agent: AgentId, input: &str) -> Result<String, String> {
        let input: WriteInput = serde_json::from_str(input).map_err(|error| error.to_string())?;
        let entry =
            DiaryEntry::new(input.text, input.evidence).map_err(|error| error.to_string())?;
        let identity = self.identity.clone();
        let at = self.clock.now();
        // Detached on purpose: the write runs outside the conversation (ADR 0005), and its
        // failure is an operational error, logged here and kept as the next version.
        tokio::spawn(async move {
            if let Err(error) = identity.write_diary(agent, entry, at).await {
                tracing::error!(%agent, error = %error_chain(&error), "could not write the diary entry");
            }
        });
        Ok("noted; the entry is written outside this conversation".into())
    }

    async fn search(&self, agent: AgentId, input: &str) -> Result<String, String> {
        let input: SearchInput = serde_json::from_str(input).map_err(|error| error.to_string())?;
        let found = self
            .identity
            .search_diary(agent, &input.query, MAX_FOUND)
            .await
            .map_err(|error| error_chain(&error))?;
        if found.is_empty() {
            return Ok("no entry holds every word of the query".into());
        }
        Ok(found.join("\n\n---\n\n"))
    }
}
