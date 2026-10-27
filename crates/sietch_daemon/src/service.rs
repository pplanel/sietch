//! What the daemon runs: a service, its health and how it reports to its supervisor.

use std::{error::Error, future::Future, sync::Arc, time::Duration};

use sietch_transport::Transport;
use tokio::{sync::watch, time::Instant};
use tokio_util::sync::CancellationToken;

/// A composition of primitives that delivers one business rule.
///
/// A service does not choose where it is reached: it delivers an endpoint to the transport it
/// names, and the daemon decides where that transport listens. It enters the daemon by being
/// registered in its [`Registry`](crate::Registry), which supervises it.
pub trait Service: Send + Sync + 'static {
    /// The transport this service is reached through; `()` when nothing outside reaches it.
    type Transport: Transport;

    /// The name the service is reported under.
    fn name(&self) -> &'static str;

    /// What this service hands its transport to serve.
    fn endpoint(&self) -> <Self::Transport as Transport>::Endpoint;

    /// Run until `cancel` fires, telling `supervisor` when the service is ready and how it is
    /// doing. The default is ready at once and Up until cancelled, for a service whose whole job
    /// is its endpoint.
    ///
    /// # Errors
    /// [`ServiceError`] when the service cannot go on; the supervisor reports it Down and keeps
    /// the other services running.
    fn run(
        &self,
        supervisor: Supervisor,
        cancel: CancellationToken,
    ) -> impl Future<Output = Result<(), ServiceError>> + Send {
        async move {
            supervisor.ready();
            supervisor.report_until(&Health::up(), &cancel).await;
            Ok(())
        }
    }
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

/// What a service last told its supervisor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report {
    /// Not ready yet.
    Starting,
    /// It could not get ready, because of the reason.
    NotReady(String),
    /// Ready, and doing as the health says.
    Running(Health),
}

/// A report and when it was made, so a service that goes silent is noticed.
#[derive(Debug, Clone)]
pub struct Reported {
    pub report: Report,
    pub at: Instant,
}

/// The channel a service reports to its supervisor through: once that it is ready (or that it
/// could not get ready), then its health, again every heartbeat, so a silent service is noticed.
#[derive(Debug, Clone)]
pub struct Supervisor {
    reports: Arc<watch::Sender<Reported>>,
    heartbeat: Duration,
}

impl Supervisor {
    /// A supervisor channel for a service expected to report every `heartbeat`, and the end the
    /// registry reads.
    pub(crate) fn new(heartbeat: Duration) -> (Self, watch::Receiver<Reported>) {
        let (reports, read) = watch::channel(Reported {
            report: Report::Starting,
            at: Instant::now(),
        });
        let supervisor = Self {
            reports: Arc::new(reports),
            heartbeat,
        };
        (supervisor, read)
    }

    /// How often the service is expected to report.
    #[must_use]
    pub const fn heartbeat(&self) -> Duration {
        self.heartbeat
    }

    /// The service is ready: the next service may start.
    pub fn ready(&self) {
        self.send(Report::Running(Health::up()));
    }

    /// The service could not get ready, because of `reason`. The next service starts anyway.
    pub fn not_ready(&self, reason: impl Into<String>) {
        self.send(Report::NotReady(reason.into()));
    }

    /// The service is doing as `health` says.
    pub fn health(&self, health: Health) {
        self.send(Report::Running(health));
    }

    /// Report `health` every heartbeat until `cancel` fires.
    pub async fn report_until(&self, health: &Health, cancel: &CancellationToken) {
        let mut beats = tokio::time::interval(self.heartbeat);
        loop {
            tokio::select! {
                () = cancel.cancelled() => return,
                _ = beats.tick() => self.health(health.clone()),
            }
        }
    }

    fn send(&self, report: Report) {
        self.reports.send_replace(Reported {
            report,
            at: Instant::now(),
        });
    }
}

/// Why a service ended before it was cancelled.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct ServiceError(Box<dyn Error + Send + Sync>);

impl ServiceError {
    /// The service ended because of `cause`.
    pub fn new(cause: impl Error + Send + Sync + 'static) -> Self {
        Self(Box::new(cause))
    }
}
