//! Agents: the free agent, which answers each query from a fresh context (ADR 0006), and the
//! middleware its loop runs through.

mod diary;
mod free_agent;
mod middleware;

pub use diary::Diary;
pub use free_agent::{AgentError, Answer, AnswerEvent, FreeAgent, Query, QueryError, ToolOutcome};
pub use middleware::{GuardrailsHook, Hook, Verdict};
