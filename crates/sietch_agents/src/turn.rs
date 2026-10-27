//! What a turn of the agent runs in: the conversation so far, a note for its prefix, the project
//! it works in, and tools that only make sense there.

use std::{fmt, path::PathBuf, sync::Arc};

use futures::future::BoxFuture;
use sietch_common::{AgentId, SessionId};
use sietch_model::{Message, ToolCall, ToolResult, ToolSpec};

/// Tools that belong to where a turn runs (a session's, the free agent's), next to the base
/// tools and the diary.
pub trait TurnTools: Send + Sync + fmt::Debug {
    /// The tools as offered to the model, always the same for this setting.
    fn specs(&self) -> Vec<ToolSpec>;

    /// Whether `name` is one of them.
    fn handles(&self, name: &str) -> bool;

    /// Run `call` for `agent`.
    fn run<'a>(&'a self, agent: AgentId, call: &'a ToolCall) -> BoxFuture<'a, ToolResult>;
}

/// Where a turn runs. The default is the free agent's: no conversation before, no note, no
/// project.
#[derive(Debug, Clone, Default)]
pub struct Setting {
    /// The session the turn belongs to, recorded with each of its model calls.
    pub session: Option<SessionId>,
    /// The conversation so far, oldest first.
    pub conversation: Vec<Message>,
    /// Added to the prefix after the agent's core, such as a session's objective.
    pub note: Option<String>,
    /// The project the turn works in: only its project rules apply.
    pub project: Option<PathBuf>,
    /// The tools of this setting.
    pub tools: Option<Arc<dyn TurnTools>>,
}
