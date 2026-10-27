//! Primitives shared by the sietch modules: no I/O, no business rules.

mod clock;
mod error_chain;
mod query_id;

pub use clock::{Clock, FixedClock, SystemClock, Timestamp};
pub use error_chain::error_chain;
pub use query_id::QueryId;
