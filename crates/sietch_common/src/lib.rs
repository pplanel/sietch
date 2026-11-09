//! Primitives shared by the sietch modules: no I/O, no business rules.

mod agent_id;
mod clock;
mod error_chain;
mod media_descriptor;
mod query_id;
mod session_id;

pub use agent_id::{AgentId, UnknownAgent};
pub use clock::{Clock, FixedClock, SystemClock, Timestamp};
pub use error_chain::error_chain;
pub use media_descriptor::MediaDescriptor;
pub use query_id::QueryId;
pub use session_id::{NotASessionId, SessionId};
