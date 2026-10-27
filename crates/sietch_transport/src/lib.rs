//! The ways to reach the daemon core (ADR 0010). Each one translates a protocol into calls on
//! [`sietch_daemon::Daemon`] and holds no logic of its own. HTTP is the first.

mod http;

pub use http::router;
