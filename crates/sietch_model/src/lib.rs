//! The model boundary: business logic talks to [`ModelProvider`], never to `rig`. In v1 the only
//! real implementation is [`AnthropicModel`]; [`ScriptedModel`] replays a script in tests.
//!
//! The conversation, `Usage` and `ModelId` are plain data and live in `sietch_common`; they are
//! re-exported here for whoever talks to a model.

mod anthropic;
mod model_provider;
mod scripted;
mod tool_spec;

pub use anthropic::AnthropicModel;
pub use model_provider::{
    BoxError, ModelError, ModelEvent, ModelProvider, ModelRequest, ModelStream,
};
pub use scripted::ScriptedModel;
pub use sietch_common::{
    AssistantTurn, CallReport, Message, ModelId, ModelIdError, NativeTurn, ToolCall, ToolResult,
    Usage,
};
pub use tool_spec::ToolSpec;
