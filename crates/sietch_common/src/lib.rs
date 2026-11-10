//! Primitives shared by the sietch modules: no I/O, no business rules.

mod agent_id;
mod clock;
mod conversation;
mod error_chain;
mod model_id;
mod opener;
mod query_id;
mod session_id;
mod stage;
mod usage;

pub use agent_id::{AgentId, UnknownAgent};
pub use clock::{Clock, FixedClock, SystemClock, Timestamp};
pub use conversation::{AssistantTurn, Message, NativeTurn, ToolCall, ToolResult};
pub use error_chain::error_chain;
pub use model_id::{ModelId, ModelIdError};
pub use opener::Opener;
pub use query_id::QueryId;
pub use session_id::{NotASessionId, SessionId};
pub use stage::Stage;
pub use usage::{CallReport, Usage};
