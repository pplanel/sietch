//! The daemon: a runtime kernel ([`Registry`], [`Supervisor`]) that runs the services registered
//! in it, and those services, modules of this crate. The registry holds what is registered and
//! knows no transport; the supervisor runs it, with the transports the services need.

mod config;
mod daemon;
mod kernel;
mod logging;
mod services;

pub use config::{Config, ConfigError, Directories, ModelConfig};
pub use daemon::{Daemon, DaemonError, local_identity};
pub use kernel::{
    Build, EntryView, Health, HealthReport, HealthView, HttpService, Lifecycle, LifecycleState,
    Logging, Mode, Plan, Registry, RegistryClosed, RegistryHandle, RegistrySnapshot, Reporter,
    Service, ServiceContext, ServiceError, ServiceHealth, ServiceId, ServiceKind, ServiceState,
    ServiceStateError, Spec, Status, SupervisionPolicy, Supervisor, TransportKind,
};
pub use logging::{LoggingError, start_logging};
pub use services::{
    ApprovalsService, ChatService, DashboardService, GuardrailsService, GuardrailsServiceError,
    HealthService, Served, ServedError, ServiceSpec, SessionsService,
};
