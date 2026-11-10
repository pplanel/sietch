//! Agents: the free agent, which answers each query from a fresh context (ADR 0006), the
//! sessions, in which an agent works toward an objective, and the middleware their loop runs
//! through.

mod diary;
mod free_agent;
mod middleware;
mod session;
mod turn;

pub use diary::Diary;
pub use free_agent::{AgentError, Answer, AnswerEvent, FreeAgent, Query, QueryError, ToolOutcome};
pub use middleware::{Hook, Verdict};
pub use session::{FreeAgentSessionTools, Objective, Session, SessionError, SessionTurn, Sessions};
// Session vocabulary lives in `sietch_common`; re-exported for whoever drives sessions.
pub use sietch_common::{Opener, Stage};
pub use turn::{Setting, TurnTools};
