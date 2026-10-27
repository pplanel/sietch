//! Agents: the free agent, which answers each query from a fresh context (ADR 0006).

mod free_agent;

pub use free_agent::{AgentError, Answer, AnswerEvent, FreeAgent, Query, QueryError};
