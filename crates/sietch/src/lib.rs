//! The sietch CLI, and the `/query` API that served ticket 01: kept here, unregistered, until a
//! service encapsulates it (ADR 0011).

mod api;
mod served;

pub use api::router;
pub use served::{Served, ServedError};
