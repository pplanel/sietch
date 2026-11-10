use std::fmt;

use futures::stream::BoxStream;
use sietch_common::{CallReport, Message, NativeTurn, ToolCall};

use crate::ToolSpec;

/// Any error a provider reports as the cause of a failure.
pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// A model's reply, as it arrives. An error is the last item.
pub type ModelStream = BoxStream<'static, Result<ModelEvent, ModelError>>;

/// A model the sietch can call.
pub trait ModelProvider: Send + Sync + fmt::Debug {
    /// Open a streamed reply to `request`. Nothing is sent until the stream is first polled; a
    /// failure, at opening or later, arrives in-band as the stream's last item.
    fn stream(&self, request: ModelRequest) -> ModelStream;
}

/// What one call asks the model: the stable prefix, the tools offered, and the conversation so
/// far, whose last message is the one to answer.
#[derive(Clone, PartialEq, Eq)]
pub struct ModelRequest {
    system: Option<String>,
    tools: Vec<ToolSpec>,
    messages: Vec<Message>,
}

impl ModelRequest {
    /// A call whose conversation is the single user message `prompt`.
    #[must_use]
    pub fn new(prompt: impl Into<String>) -> Self {
        Self {
            system: None,
            tools: Vec::new(),
            messages: vec![Message::User(prompt.into())],
        }
    }

    /// A call whose conversation is `messages`, the last of which is the one to answer.
    #[must_use]
    pub const fn from_messages(messages: Vec<Message>) -> Self {
        Self {
            system: None,
            tools: Vec::new(),
            messages,
        }
    }

    /// This call with `system` as its stable prefix: the instructions that come before the
    /// conversation and that the provider can cache across calls.
    #[must_use]
    pub fn with_system(mut self, system: impl Into<String>) -> Self {
        self.system = Some(system.into());
        self
    }

    /// This call offering `tools`. They come first in the cached prefix, so they never change
    /// from one call to the next (ADR 0003).
    #[must_use]
    pub fn with_tools(mut self, tools: Vec<ToolSpec>) -> Self {
        self.tools = tools;
        self
    }

    /// This call with `message` added at the end of the conversation.
    #[must_use]
    pub fn then(mut self, message: Message) -> Self {
        self.messages.push(message);
        self
    }

    /// The stable prefix, if the call has one.
    #[must_use]
    pub fn system(&self) -> Option<&str> {
        self.system.as_deref()
    }

    /// The tools offered.
    #[must_use]
    pub fn tools(&self) -> &[ToolSpec] {
        &self.tools
    }

    /// The conversation, oldest first.
    #[must_use]
    pub fn messages(&self) -> &[Message] {
        &self.messages
    }
}

impl fmt::Debug for ModelRequest {
    /// The prefix carries an agent's private identity and the messages can carry the content of
    /// any file a tool read, so only sizes are shown.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModelRequest")
            .field("system_bytes", &self.system.as_ref().map(String::len))
            .field("tools", &self.tools.len())
            .field("messages", &self.messages.len())
            .finish()
    }
}

/// One item of a model's reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelEvent {
    /// A fragment of the answer text.
    Text(String),
    /// A fragment of the summarized reasoning.
    Reasoning(String),
    /// A complete call to a tool, which the caller runs and answers in the next call.
    ToolCall(ToolCall),
    /// The provider's own encoding of the whole turn, to replay in the next call. Comes just
    /// before [`Self::Finished`], when the provider has one.
    Native(NativeTurn),
    /// The reply ended; what the call consumed and reasoned. Always the last event of a reply that
    /// did not fail.
    Finished(CallReport),
}

/// Why a model call failed.
#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    /// The request could not be built or sent.
    #[error("could not open the model call")]
    Open(#[source] BoxError),
    /// The reply broke off, or the provider rejected the call.
    #[error("the model reply failed")]
    Reply(#[source] BoxError),
    /// The provider ended the reply reporting that the turn failed, such as a refusal.
    #[error("the model reported a failed turn: {reason}")]
    Failed {
        /// The provider's explanation.
        reason: String,
    },
    /// The provider did not report a token count the ledger needs.
    #[error("the model reply did not report its {0}")]
    MissingUsage(&'static str),
    /// The provider reported more cached input tokens than input tokens.
    #[error("the model reply reported more cached input tokens than input tokens")]
    InconsistentUsage,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_requests_debug_hides_the_prefix_and_the_messages() {
        let shown = format!(
            "{:?}",
            ModelRequest::new("Hi").with_system("a very private self")
        );
        assert!(!shown.contains("private"), "{shown}");
        assert!(!shown.contains("Hi"), "{shown}");
    }
}
