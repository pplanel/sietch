//! The transports, a primitive: what carries a service's communication. A transport holds no
//! logic of its own; each service chooses the ones that fit it (ADR 0011).

mod http;

pub use http::{Http, HttpError};
