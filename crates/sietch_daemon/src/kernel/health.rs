//! The health of the running services and transports, as the supervisor last saw it.

use tokio::sync::watch;

use super::{Health, Status};

/// The answer of every registered service in one round of checks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HealthReport {
    services: Vec<ServiceHealth>,
}

impl HealthReport {
    pub(crate) const fn new(services: Vec<ServiceHealth>) -> Self {
        Self { services }
    }

    /// Each service's health, in registration order.
    #[must_use]
    pub fn services(&self) -> &[ServiceHealth] {
        &self.services
    }

    /// The worst status among the services; `Up` when there is none.
    #[must_use]
    pub fn status(&self) -> Status {
        self.services
            .iter()
            .map(|service| service.health.status())
            .max()
            .unwrap_or(Status::Up)
    }
}

/// One service's health.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceHealth {
    name: String,
    health: Health,
}

impl ServiceHealth {
    pub(crate) const fn new(name: String, health: Health) -> Self {
        Self { name, health }
    }

    /// The service's id, or the transport's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The service's health.
    #[must_use]
    pub const fn health(&self) -> &Health {
        &self.health
    }
}

/// A view of the latest [`HealthReport`], kept current by the supervisor.
#[derive(Debug, Clone)]
pub struct HealthView(watch::Receiver<HealthReport>);

impl HealthView {
    pub(crate) const fn new(report: watch::Receiver<HealthReport>) -> Self {
        Self(report)
    }

    /// The latest report; empty before the first round of checks.
    #[must_use]
    pub fn current(&self) -> HealthReport {
        self.0.borrow().clone()
    }
}
