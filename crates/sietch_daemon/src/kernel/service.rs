//! What the daemon runs: a service, the kind it is registered as, how it runs and how it reports
//! to the supervisor.

use std::{error::Error, fmt, future::Future, sync::Arc, time::Duration};

use futures::future::{BoxFuture, FutureExt as _};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sietch_transport::HttpRoutes;
use tokio::{sync::watch, time::Instant};
use tokio_util::sync::CancellationToken;

use super::{Logging, RegistryHandle, ServiceState};

/// What a service is registered as: a value naming the service and its settings.
///
/// Only the spec goes to the runtime state, so a daemon can converge to the services another one
/// runs; the [`Registry`](super::Registry) turns it into the service itself.
pub trait Spec:
    Clone + Eq + fmt::Debug + Serialize + DeserializeOwned + Send + Sync + 'static
{
}

impl<T> Spec for T where
    T: Clone + Eq + fmt::Debug + Serialize + DeserializeOwned + Send + Sync + 'static
{
}

/// A composition of primitives that delivers one business rule.
///
/// The base of every service. What every service has, with a default, is a method here
/// ([`mode`](Self::mode), [`logging`](Self::logging)); what only some have is a supertrait over
/// this one, reached through the variant of [`ServiceKind`] it is registered as (an
/// [`HttpService`] is reached over HTTP).
pub trait Service: Send + Sync + 'static {
    /// The spec of the daemon this service runs in.
    type Spec: Spec;

    /// The name the service is reported under; the registry makes its id from it.
    fn name(&self) -> &'static str;

    /// How the service runs: for good, once, or again and again.
    fn mode(&self) -> Mode {
        Mode::LongRunning
    }

    /// Where its logs go: the daemon's logger unless the service says otherwise.
    fn logging(&self) -> Logging {
        Logging::daemon()
    }

    /// Run until `cancel` fires (or, for a [`Mode::Task`] or a [`Mode::Every`], until done),
    /// telling the supervisor through `cx.reporter` when it is ready and how it is doing. The
    /// default is ready at once and Up until cancelled, for a service whose whole job is to be
    /// reached.
    ///
    /// # Errors
    /// [`ServiceError`] when the service cannot go on; the supervisor reports it failed and keeps
    /// the other services running.
    fn run(
        &self,
        cx: ServiceContext<Self::Spec>,
        cancel: CancellationToken,
    ) -> impl Future<Output = Result<(), ServiceError>> + Send {
        async move {
            cx.reporter.ready();
            cx.reporter.report_until(&Health::up(), &cancel).await;
            Ok(())
        }
    }
}

/// A service reached over HTTP: its routes are mounted on the HTTP transport while it runs.
pub trait HttpService: Service {
    /// The routes to mount, the public ones apart from the protected ones.
    fn routes(&self) -> HttpRoutes;
}

/// How a service runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Until the daemon stops; ending before is a failure.
    LongRunning,
    /// Once, to its end.
    Task,
    /// Once, then again this long after each run ends, never two runs at once.
    Every(Duration),
}

/// A transport that services are reached through; the supervisor starts one when a service to run
/// needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TransportKind {
    /// HTTP, on the daemon's one listener.
    Http,
}

/// A service as it is registered: what it is ([`internal`](Self::internal), reached by no one
/// outside; [`http`](Self::http), reached over HTTP), holding the service.
pub struct ServiceKind<S>(Kind<S>);

/// Every kind of service there is. A new transport is a new variant with its supertrait.
enum Kind<S> {
    Internal(Arc<dyn Erased<S>>),
    Http(Arc<dyn ErasedHttp<S>>),
}

impl<S: Spec> ServiceKind<S> {
    /// `service`, reached by nothing outside the daemon.
    pub fn internal(service: impl Service<Spec = S>) -> Self {
        Self(Kind::Internal(Arc::new(service)))
    }

    /// `service`, reached over HTTP through its routes.
    pub fn http(service: impl HttpService<Spec = S>) -> Self {
        Self(Kind::Http(Arc::new(service)))
    }

    /// The transport this service needs, if any.
    #[must_use]
    pub const fn transport(&self) -> Option<TransportKind> {
        match self.0 {
            Kind::Internal(_) => None,
            Kind::Http(_) => Some(TransportKind::Http),
        }
    }

    /// The service's name.
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.service().name()
    }

    /// The service itself, to supervise.
    pub(crate) fn service(&self) -> Arc<dyn Erased<S>> {
        match &self.0 {
            Kind::Internal(service) => Arc::clone(service),
            Kind::Http(service) => {
                // Trait upcasting: an HTTP service is a service.
                let http: Arc<dyn ErasedHttp<S>> = Arc::clone(service);
                let service: Arc<dyn Erased<S>> = http;
                service
            }
        }
    }

    /// The routes to mount, for a service reached over HTTP.
    pub(crate) fn http_routes(&self) -> Option<HttpRoutes> {
        match &self.0 {
            Kind::Internal(_) => None,
            Kind::Http(service) => Some(service.routes()),
        }
    }
}

impl<S> Clone for ServiceKind<S> {
    fn clone(&self) -> Self {
        Self(match &self.0 {
            Kind::Internal(service) => Kind::Internal(Arc::clone(service)),
            Kind::Http(service) => Kind::Http(Arc::clone(service)),
        })
    }
}

impl<S> fmt::Debug for ServiceKind<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (kind, name) = match &self.0 {
            Kind::Internal(service) => ("Internal", service.name()),
            Kind::Http(service) => ("Http", service.name()),
        };
        f.debug_tuple(kind).field(&name).finish()
    }
}

/// A service with its future boxed, so services of every type sit in one list. `Service` itself
/// returns `impl Future`, which a trait object cannot.
pub trait Erased<S>: Send + Sync {
    fn name(&self) -> &'static str;
    fn mode(&self) -> Mode;
    fn logging(&self) -> Logging;
    fn run(
        self: Arc<Self>,
        cx: ServiceContext<S>,
        cancel: CancellationToken,
    ) -> BoxFuture<'static, Result<(), ServiceError>>;
}

impl<T: Service> Erased<T::Spec> for T {
    fn name(&self) -> &'static str {
        Service::name(self)
    }

    fn mode(&self) -> Mode {
        Service::mode(self)
    }

    fn logging(&self) -> Logging {
        Service::logging(self)
    }

    fn run(
        self: Arc<Self>,
        cx: ServiceContext<T::Spec>,
        cancel: CancellationToken,
    ) -> BoxFuture<'static, Result<(), ServiceError>> {
        // The service is run inside the future, so a panic before it returns its future is caught
        // like any other.
        async move { Service::run(self.as_ref(), cx, cancel).await }.boxed()
    }
}

/// An HTTP service, erased like [`Erased`].
pub trait ErasedHttp<S>: Erased<S> {
    fn routes(&self) -> HttpRoutes;
}

impl<T: HttpService> ErasedHttp<T::Spec> for T {
    fn routes(&self) -> HttpRoutes {
        HttpService::routes(self)
    }
}

/// What a service gets to run with: where it reports, the registry it may add services to, and
/// its own part of the runtime state.
#[derive(Debug, Clone)]
pub struct ServiceContext<S> {
    /// Where the service tells the supervisor it is ready and how it is doing.
    pub reporter: Reporter,
    /// The registry, to add services to; what this service registers is recorded as its.
    pub registry: RegistryHandle<S>,
    /// The service's part of the runtime state, `services/<id>/data`.
    pub state: ServiceState,
}

/// How a service is doing: `Up`, or `Degraded` or `Down` with the reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", content = "reason", rename_all = "snake_case")]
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

/// What a service last told the supervisor.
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

/// The channel a service reports to the supervisor through: once that it is ready (or that it
/// could not get ready), then its health, again every heartbeat, so a silent service is noticed.
#[derive(Debug, Clone)]
pub struct Reporter {
    reports: Arc<watch::Sender<Reported>>,
    heartbeat: Duration,
}

impl Reporter {
    /// A channel for a service expected to report every `heartbeat`, and the end the supervisor
    /// reads.
    pub(crate) fn new(heartbeat: Duration) -> (Self, watch::Receiver<Reported>) {
        let (reports, read) = watch::channel(Reported {
            report: Report::Starting,
            at: Instant::now(),
        });
        let reporter = Self {
            reports: Arc::new(reports),
            heartbeat,
        };
        (reporter, read)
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

    /// The health the service last reported, if it is running.
    pub(crate) fn last_health(&self) -> Option<Health> {
        match &self.reports.borrow().report {
            Report::Running(health) => Some(health.clone()),
            Report::Starting | Report::NotReady(_) => None,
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
