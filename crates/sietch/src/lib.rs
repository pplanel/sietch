//! The sietch binary's library half: the daemon's configuration. The core is `sietch_daemon`, and
//! the ways to reach it are in `sietch_transport`.

mod config;

pub use config::{Config, ConfigError, Directories, ModelConfig, log_filter};
