//! The services of the daemon. Each composes primitives to deliver one business rule.

mod health;

pub use health::HealthService;
