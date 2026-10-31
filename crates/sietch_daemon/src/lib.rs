//! The daemon: a runtime kernel that runs the services registered in it (ADR 0011). The kernel
//! (registry, health, service lifecycle) names no transport; the services, modules of this crate,
//! choose theirs.

mod config;
mod daemon;
mod health;
mod logging;
mod registry;
mod service;
mod services;

pub use config::{Config, ConfigError, Directories, ModelConfig};
pub use daemon::{Daemon, DaemonError, local_identity};
pub use health::{HealthReport, HealthView, ServiceHealth};
pub use logging::{LoggingError, start_logging};
pub use registry::{Registry, RegistryError, SupervisionPolicy};
pub use service::{Health, Service, ServiceError, Status, Supervisor};
pub use services::{
    ApprovalsService, ChatService, DashboardService, GuardrailsService, GuardrailsServiceError,
    HealthService, Served, ServedError, SessionsService,
};
