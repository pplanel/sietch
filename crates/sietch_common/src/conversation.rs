//! The conversation of a session: what the model is told, what it says and asks, and what it is
//! told back. Plain data; the model boundary that produces and consumes it is `sietch_model`.

use std::fmt;

use serde::{Deserialize, Serialize};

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
/// the provider needs back (such as signed reasoning) is lost.
///
/// It is opaque: only the provider that made it can read it, and only that provider's adapter
/// should build one. `Debug` shows its size, never its content.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NativeTurn(String);

impl NativeTurn {
    /// The turn encoded as `encoding`, in the provider's own format.
    #[must_use]
    pub const fn new(encoding: String) -> Self {
        Self(encoding)
    }

    /// The encoding, to give back to the provider that made it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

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

/// One message of a conversation.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_has_the_json_shape_the_state_and_the_ledger_keep() {
        let user = serde_json::to_value(Message::User("hi".to_owned())).expect("serializes");
        assert_eq!(user, serde_json::json!({"role": "user", "content": "hi"}));

        let results = Message::ToolResults(vec![ToolResult {
            call_id: "c1".to_owned(),
            name: "read".to_owned(),
            content: "text".to_owned(),
            is_error: false,
        }]);
        let json = serde_json::to_value(&results).expect("serializes");
        assert_eq!(json["role"], "tool_results");
        assert_eq!(
            serde_json::from_value::<Message>(json).expect("parses"),
            results
        );
    }

    #[test]
    fn a_native_turn_shows_its_size_and_never_its_content() {
        let native = NativeTurn::new("signed reasoning".to_owned());
        let shown = format!("{native:?}");
        assert!(!shown.contains("signed"), "{shown}");
        assert_eq!(native.as_str(), "signed reasoning");
    }
}
