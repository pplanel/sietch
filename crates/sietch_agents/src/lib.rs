//! Agents: the free agent, which answers each query from a fresh context (ADR 0006), the
//! sessions, in which an agent works toward an objective, and the middleware their loop runs
//! through.

mod diary;
mod free_agent;
mod middleware;
mod session;
mod turn;
mod voice;

pub use diary::Diary;
pub use free_agent::{AgentError, Answer, AnswerEvent, FreeAgent, Query, QueryError, ToolOutcome};
pub use middleware::{Hook, Verdict};
pub use session::{
    FreeAgentSessionTools, Objective, Opener, Session, SessionError, SessionTurn, Sessions, Stage,
};
pub use turn::{Setting, TurnTools};
pub use voice::Voice;
