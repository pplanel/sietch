//! The kernel: what the daemon is made of, whatever services it runs. The registry holds the
//! services and their place in the runtime state; the supervisor runs them, with the transports
//! they need. A service is the base trait; what only some services have is a supertrait over it,
//! reached through the [`ServiceKind`] it is registered as.

mod health;
mod http;
mod lifecycle;
mod logging;
mod registry;
mod service;
mod supervisor;

pub use health::{HealthReport, HealthView, ServiceHealth};
pub use lifecycle::{Lifecycle, LifecycleState, ServiceId, ServiceState, ServiceStateError};
pub use logging::Logging;
pub use registry::{
    Build, EntryView, Plan, Registry, RegistryClosed, RegistryHandle, RegistrySnapshot,
};
pub use service::{
    Health, HttpService, Mode, Reporter, Service, ServiceContext, ServiceError, ServiceKind, Spec,
    Status, TransportKind,
};
pub use supervisor::{SupervisionPolicy, Supervisor};
