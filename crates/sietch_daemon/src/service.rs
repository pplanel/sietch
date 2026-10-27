//! What the daemon runs: a service, its health and the signal that stops it.

use std::{error::Error, fmt};

use futures::future::BoxFuture;
use tokio::sync::watch;

/// A composition of primitives that delivers one business rule. A service enters the daemon by
/// being registered in its [`Registry`](crate::Registry), which runs it, stops it and polls its
/// health.
pub trait Service: Send + Sync + fmt::Debug {
    /// The name the service is reported under.
    fn name(&self) -> &'static str;

    /// Run until `shutdown` is requested.
    ///
    /// # Errors
    /// [`ServiceError`] when the service cannot go on; the registry reports it Down and keeps the
    /// other services running.
    fn run(&self, shutdown: Shutdown) -> BoxFuture<'_, Result<(), ServiceError>>;

    /// How the service is doing right now.
    fn health(&self) -> BoxFuture<'_, Health>;
}

/// How a service is doing: `Up`, or `Degraded` or `Down` with the reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Health {
    /// Doing its job.
    Up,
    /// Doing its job, but not fully.
    Degraded(String),
    /// Not doing its job.
    Down(String),
}

impl Health {
    /// The service is doing its job.
    #[must_use]
    pub const fn up() -> Self {
        Self::Up
    }

    /// The service is doing its job, but not fully, because of `reason`.
    #[must_use]
    pub fn degraded(reason: impl Into<String>) -> Self {
        Self::Degraded(reason.into())
    }

    /// The service is not doing its job, because of `reason`.
    #[must_use]
    pub fn down(reason: impl Into<String>) -> Self {
        Self::Down(reason.into())
    }

    /// The status, without the reason.
    #[must_use]
    pub const fn status(&self) -> Status {
        match self {
            Self::Up => Status::Up,
            Self::Degraded(_) => Status::Degraded,
            Self::Down(_) => Status::Down,
        }
    }

    /// Why the service is not `Up`, if it is not.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Up => None,
            Self::Degraded(reason) | Self::Down(reason) => Some(reason),
        }
    }
}

/// A health status, ordered from best to worst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    /// Doing its job.
    Up,
    /// Doing its job, but not fully.
    Degraded,
    /// Not doing its job.
    Down,
}

/// The signal that tells a running service to stop.
#[derive(Debug, Clone)]
pub struct Shutdown(watch::Receiver<bool>);

impl Shutdown {
    /// A signal and the sender that requests it.
    pub(crate) fn new() -> (watch::Sender<bool>, Self) {
        let (request, requested) = watch::channel(false);
        (request, Self(requested))
    }

    /// Resolves once the shutdown is requested.
    pub async fn requested(mut self) {
        if self.0.wait_for(|requested| *requested).await.is_err() {
            // The sender is gone: nobody is left to run this service, which is a shutdown too.
            tracing::debug!("the registry is gone; shutting down");
        }
    }
}

/// Why a service ended before its shutdown.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct ServiceError(Box<dyn Error + Send + Sync>);

impl ServiceError {
    /// The service ended because of `cause`.
    pub fn new(cause: impl Error + Send + Sync + 'static) -> Self {
        Self(Box::new(cause))
    }
}
