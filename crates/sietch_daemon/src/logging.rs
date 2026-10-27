//! The daemon's logging: structured, filtered by `RUST_LOG`.

use std::error::Error;

use crate::{ConfigError, config::log_filter};

/// Why the logging could not start.
#[derive(Debug, thiserror::Error)]
pub enum LoggingError {
    /// The filter could not be read.
    #[error("could not read the log filter")]
    Filter(#[from] ConfigError),
    /// A logger is already installed in this process.
    #[error("could not install the logger")]
    Install(#[source] Box<dyn Error + Send + Sync>),
}

/// Install the process's logger, filtered by `RUST_LOG` (`info` when unset).
///
/// # Errors
/// [`LoggingError`] when the filter is not valid Unicode or a logger is already installed.
pub fn start_logging() -> Result<(), LoggingError> {
    tracing_subscriber::fmt()
        .with_env_filter(log_filter()?)
        .try_init()
        .map_err(LoggingError::Install)
}
