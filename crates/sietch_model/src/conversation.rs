//! A conversation with tools: what the model is offered, what it asks, and what it is told back.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A tool offered to the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSpec {
    /// The name the model calls it by.
    pub name: String,
    /// What it does and when to use it, for the model.
    pub description: String,
    /// The JSON Schema of its input, as JSON text.
    pub input_schema: String,
}

/// A call the model made to a tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCall {
    /// The id the result must answer.
    pub id: String,
    /// The tool called.
    pub name: String,
    /// Its input, as JSON text.
    pub input: String,
}

/// What a tool call gave back, told to the model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolResult {
    /// The id of the call it answers.
    pub call_id: String,
    /// The tool that ran.
    pub name: String,
    /// What the tool returned, or why it did not run.
    pub content: String,
    /// Whether the tool failed or was refused.
    pub is_error: bool,
}

/// The provider's own encoding of an assistant turn, replayed as is on the next call so nothing
/// the provider needs back (such as signed reasoning) is lost. Opaque to everyone else.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NativeTurn(pub(crate) String);

impl fmt::Debug for NativeTurn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("NativeTurn").field(&self.0.len()).finish()
    }
}

/// What the model said in one turn.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AssistantTurn {
    /// Its text.
    pub text: String,
    /// The tools it called, in order.
    pub tool_calls: Vec<ToolCall>,
    /// The provider's encoding of the turn, when it gave one.
    pub native: Option<NativeTurn>,
}

/// One message of the conversation sent to the model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "role", content = "content", rename_all = "snake_case")]
pub enum Message {
    /// What the user said.
    User(String),
    /// What the model said, tool calls included.
    Assistant(AssistantTurn),
    /// The results of the tool calls of the turn before.
    ToolResults(Vec<ToolResult>),
}
