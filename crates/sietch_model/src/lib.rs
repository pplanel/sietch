//! The model boundary: business logic talks to [`ModelProvider`], never to `rig`. In v1 the only
//! real implementation is [`AnthropicModel`]; [`ScriptedModel`] replays a script in tests.

mod anthropic;
mod conversation;
mod model_provider;
mod scripted;

pub use anthropic::AnthropicModel;
pub use conversation::{AssistantTurn, Message, NativeTurn, ToolCall, ToolResult, ToolSpec};
pub use model_provider::{
    BoxError, CallReport, ModelError, ModelEvent, ModelId, ModelIdError, ModelProvider,
    ModelRequest, ModelStream, Usage,
};
pub use scripted::ScriptedModel;
