//! The transports, a primitive: what carries a service's communication. A transport, configured
//! by the daemon, decides where it listens; services mount on it what it serves while they run. A
//! transport holds no logic of its own.

mod http;

pub use http::{Http, HttpError, HttpRoutes, MountError, Mounted, Routes};
