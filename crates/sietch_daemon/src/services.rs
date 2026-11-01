//! The services of the daemon. Each composes primitives to deliver one business rule.

mod approvals;
mod chat;
mod dashboard;
mod guardrails;
mod health;
mod sessions;

pub use approvals::ApprovalsService;
pub use chat::{ChatService, Served, ServedError};
pub use dashboard::DashboardService;
pub use guardrails::{GuardrailsService, GuardrailsServiceError};
pub use health::HealthService;
use serde::{Deserialize, Serialize};
pub use sessions::SessionsService;

/// Every service this daemon can run, as it is registered and kept in the runtime state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceSpec {
    /// [`HealthService`].
    Health,
    /// [`GuardrailsService`].
    Guardrails,
    /// [`ChatService`].
    Chat,
    /// [`SessionsService`].
    Sessions,
    /// [`ApprovalsService`].
    Approvals,
    /// [`DashboardService`].
    Dashboard,
}

impl ServiceSpec {
    /// The services every daemon runs, in the order they start.
    pub const BASE: [Self; 6] = [
        Self::Health,
        Self::Guardrails,
        Self::Chat,
        Self::Sessions,
        Self::Approvals,
        Self::Dashboard,
    ];
}
