//! The services of the daemon. Each composes primitives to deliver one business rule.

mod approvals;
mod chat;
mod health;

pub use approvals::ApprovalsService;
pub use chat::{ChatService, Served, ServedError};
pub use health::HealthService;
