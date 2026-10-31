//! The transports, a primitive: what carries a service's communication. A service delivers an
//! endpoint its transport knows how to serve; the transport, configured by the daemon, decides
//! where it listens. A transport holds no logic of its own (ADR 0011).

mod http;
mod transport;

pub use http::{Http, HttpError, HttpRoutes, MountError, Mounted, Routes};
pub use transport::Transport;
