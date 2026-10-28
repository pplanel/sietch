use serde::{Deserialize, Serialize};
use sietch_common::{AgentId, QueryId, Timestamp};

/// One thing that happened to a query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    /// The query it happened to.
    pub query: QueryId,
    /// The agent the query was asked of.
    pub agent: AgentId,
    /// When.
    pub at: Timestamp,
    /// What.
    pub event: HistoryEvent,
}

/// What happened to a query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HistoryEvent {
    /// Pedro asked.
    Asked {
        /// The query text.
        text: String,
    },
    /// The agent answered in full.
    Answered {
        /// The whole answer.
        text: String,
    },
    /// The agent used a tool, or was refused one.
    UsedTool {
        /// The tool.
        name: String,
        /// Its input, as the model sent it.
        input: String,
        /// What it returned, or why it did not run.
        outcome: String,
        /// Whether it failed or was refused.
        is_error: bool,
    },
    /// The answer broke off.
    Failed {
        /// What was answered before it broke off.
        partial: String,
        /// Why it broke off.
        reason: String,
    },
}
