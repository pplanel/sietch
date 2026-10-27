//! The daemon's supervisor: where services and transports are registered. It starts each service
//! once the one before it is ready, hands each transport the endpoints of the services that chose
//! it, keeps the health of all of them, and stops everything in reverse.

use std::{
    any::{Any, TypeId, type_name},
    error::Error,
    future::Future,
    panic::AssertUnwindSafe,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use futures::future::{BoxFuture, FutureExt as _};
use sietch_common::error_chain;
use sietch_transport::Transport;
use tokio::{sync::watch, task::JoinHandle, time::Instant};
use tokio_util::sync::CancellationToken;

use crate::{
    Health, Service, Supervisor,
    health::{HealthReport, HealthView, ServiceHealth},
    service::{Report, Reported},
};

/// How the registry supervises: how often a service reports, when its silence counts as Down,
/// and how long the next service waits for it to get ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SupervisionPolicy {
    /// How often a running service reports its health, and how often the registry reads it.
    pub heartbeat: Duration,
    /// A running service that has not reported for this long is Down.
    pub stale_after: Duration,
    /// How long the next service waits for this one to get ready before it starts anyway.
    pub ready_timeout: Duration,
}

impl Default for SupervisionPolicy {
    fn default() -> Self {
        Self {
            heartbeat: Duration::from_secs(5),
            stale_after: Duration::from_secs(15),
            ready_timeout: Duration::from_secs(30),
        }
    }
}

/// Why a service could not be registered.
#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    /// The service chose a transport the daemon does not serve.
    #[error("the service {service} needs the transport {transport}, which is not registered")]
    NoTransport {
        /// The service.
        service: &'static str,
        /// The transport's type.
        transport: &'static str,
    },
}

/// The services and transports of a daemon, and their supervision.
pub struct Registry {
    policy: SupervisionPolicy,
    services: Vec<Entry>,
    transports: Vec<Box<dyn Slot>>,
    report: watch::Sender<HealthReport>,
}

impl std::fmt::Debug for Registry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Registry")
            .field("policy", &self.policy)
            .field("services", &self.services.len())
            .field("transports", &self.transports.len())
            .finish_non_exhaustive()
    }
}

impl Registry {
    /// An empty registry that supervises as `policy` says. It already serves `()`, the transport
    /// of services nothing outside reaches.
    #[must_use]
    pub fn new(policy: SupervisionPolicy) -> Self {
        let mut registry = Self {
            policy,
            services: Vec::new(),
            transports: Vec::new(),
            report: watch::Sender::new(HealthReport::default()),
        };
        registry.serve(());
        registry
    }

    /// Serve `transport`: the services registered with it as their transport are reached through
    /// it. It starts once every service has started, and stops first.
    pub fn serve<T: Transport>(&mut self, transport: T) {
        self.transports.push(Box::new(TransportSlot {
            transport,
            endpoints: Vec::new(),
        }));
    }

    /// Add `service`, to start once the ones already registered are ready. Its endpoint goes to
    /// its transport.
    ///
    /// # Errors
    /// [`RegistryError::NoTransport`] when the daemon does not serve the service's transport.
    pub fn register<S: Service>(&mut self, service: S) -> Result<(), RegistryError> {
        let slot = self
            .transports
            .iter_mut()
            .find_map(|slot| slot.as_any().downcast_mut::<TransportSlot<S::Transport>>())
            .ok_or_else(|| RegistryError::NoTransport {
                service: service.name(),
                transport: type_name::<S::Transport>(),
            })?;
        slot.endpoints.push(service.endpoint());
        self.services.push(Entry::new(Arc::new(service)));
        Ok(())
    }

    /// The health of the registered services and transports, updated every heartbeat.
    #[must_use]
    pub fn health(&self) -> HealthView {
        HealthView::new(self.report.subscribe())
    }

    /// Start every service in order, each once the one before is ready, then the transports;
    /// keep their health until `shutdown` resolves; then stop the transports, and the services in
    /// reverse. A service or transport that panics or fails is reported Down; the others keep
    /// running.
    pub async fn run(self, shutdown: impl Future<Output = ()> + Send) {
        let Self {
            policy,
            services,
            transports,
            report,
        } = self;
        let mut started = Vec::new();
        for entry in &services {
            started.push(entry.start(policy).await);
        }
        // `()` reaches no one: there is nothing to serve, nor to report.
        let serving: Vec<Running> = transports
            .into_iter()
            .filter(|slot| slot.reaches_anyone())
            .map(Running::transport)
            .collect();
        tokio::select! {
            () = shutdown => {}
            () = keep_health(&report, policy, &started, &serving) => {}
        }
        for running in serving.into_iter().chain(started.into_iter().rev()) {
            running.stop().await;
        }
    }
}

/// Read every service's and transport's health each heartbeat into `report`, forever.
async fn keep_health(
    report: &watch::Sender<HealthReport>,
    policy: SupervisionPolicy,
    services: &[Running],
    transports: &[Running],
) {
    let mut beats = tokio::time::interval(policy.heartbeat);
    loop {
        beats.tick().await;
        let now = Instant::now();
        let healths = services
            .iter()
            .chain(transports)
            .map(|running| running.health(now, policy.stale_after))
            .collect();
        report.send_replace(HealthReport::new(healths));
    }
}

/// Why an erased service or transport ended.
type BoxError = Box<dyn Error + Send + Sync>;

/// A registered service, with the type of its transport erased.
struct Entry {
    service: Arc<dyn Run>,
}

impl Entry {
    fn new(service: Arc<dyn Run>) -> Self {
        Self { service }
    }

    /// Spawn the service's run and wait, up to the policy's timeout, until it is ready, could not
    /// get ready, or ended.
    async fn start(&self, policy: SupervisionPolicy) -> Running {
        let name = self.service.name();
        let (supervisor, mut reports) = Supervisor::new(policy.heartbeat);
        let cancel = CancellationToken::new();
        let run = Arc::clone(&self.service).run(supervisor, cancel.clone());
        let running = Running::spawn(name, cancel, Some(reports.clone()), run);
        let ready = reports.wait_for(|reported| !matches!(reported.report, Report::Starting));
        match tokio::time::timeout(policy.ready_timeout, ready).await {
            Ok(Ok(_)) => {}
            // The service's channel closed: its run ended, which its task records.
            Ok(Err(_)) => tracing::debug!(service = name, "the service ended before it was ready"),
            Err(_) => tracing::warn!(service = name, "not ready in time; starting the next one"),
        }
        running
    }
}

/// A started service or transport: how to stop it, its task, what it reports and why it ended.
struct Running {
    name: &'static str,
    cancel: CancellationToken,
    reports: Option<watch::Receiver<Reported>>,
    ended: Arc<Mutex<Option<Health>>>,
    task: JoinHandle<()>,
}

impl Running {
    /// Spawn `run`; when it ends before it is cancelled, record why.
    fn spawn(
        name: &'static str,
        cancel: CancellationToken,
        reports: Option<watch::Receiver<Reported>>,
        run: BoxFuture<'static, Result<(), BoxError>>,
    ) -> Self {
        let ended = Arc::new(Mutex::new(None));
        let record = Arc::clone(&ended);
        let stopping = cancel.clone();
        let task = tokio::spawn(async move {
            let outcome = AssertUnwindSafe(run).catch_unwind().await;
            let health = match outcome {
                Ok(Ok(())) if stopping.is_cancelled() => return,
                Ok(Ok(())) => Health::down("stopped"),
                Ok(Err(error)) => {
                    let reason = error_chain(error.as_ref());
                    tracing::error!(name, error = %reason, "failed");
                    Health::down(format!("failed: {reason}"))
                }
                Err(panic) => {
                    let message = panic_message(panic.as_ref());
                    tracing::error!(name, %message, "panicked");
                    Health::down(format!("panicked: {message}"))
                }
            };
            *record.lock().unwrap_or_else(PoisonError::into_inner) = Some(health);
        });
        Self {
            name,
            cancel,
            reports,
            ended,
            task,
        }
    }

    /// Spawn a transport serving the endpoints its services delivered.
    fn transport(slot: Box<dyn Slot>) -> Self {
        let name = slot.name();
        let cancel = CancellationToken::new();
        let serve = slot.serve(cancel.clone());
        Self::spawn(name, cancel, None, serve)
    }

    /// Its health at `now`: why it ended; for a service, what it last reported, unless that is
    /// older than `stale_after`; for a transport, Up while it serves.
    fn health(&self, now: Instant, stale_after: Duration) -> ServiceHealth {
        let ended = self
            .ended
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let health = ended.unwrap_or_else(|| {
            self.reports.as_ref().map_or_else(Health::up, |reports| {
                let reported = reports.borrow().clone();
                match reported.report {
                    Report::Starting => Health::down("not ready"),
                    Report::NotReady(reason) => Health::down(format!("not ready: {reason}")),
                    Report::Running(_) if now - reported.at > stale_after => {
                        Health::down(format!("silent for more than {stale_after:?}"))
                    }
                    Report::Running(health) => health,
                }
            })
        });
        ServiceHealth::new(self.name, health)
    }

    /// Cancel it and wait for it to end.
    async fn stop(self) {
        self.cancel.cancel();
        if let Err(error) = self.task.await {
            tracing::error!(name = self.name, %error, "its task was lost");
        }
    }
}

/// A service with its transport's type erased, so services of every transport sit in one list.
trait Run: Send + Sync {
    fn name(&self) -> &'static str;
    fn run(
        self: Arc<Self>,
        supervisor: Supervisor,
        cancel: CancellationToken,
    ) -> BoxFuture<'static, Result<(), BoxError>>;
}

impl<S: Service> Run for S {
    fn name(&self) -> &'static str {
        Service::name(self)
    }

    fn run(
        self: Arc<Self>,
        supervisor: Supervisor,
        cancel: CancellationToken,
    ) -> BoxFuture<'static, Result<(), BoxError>> {
        // The service is run inside the future, so a panic before it returns its run is caught
        // like any other.
        async move {
            Service::run(self.as_ref(), supervisor, cancel)
                .await
                .map_err(BoxError::from)
        }
        .boxed()
    }
}

/// A transport and the endpoints delivered to it, with its type erased.
trait Slot: Send {
    fn name(&self) -> &'static str;
    fn reaches_anyone(&self) -> bool;
    fn as_any(&mut self) -> &mut dyn Any;
    fn serve(
        self: Box<Self>,
        cancel: CancellationToken,
    ) -> BoxFuture<'static, Result<(), BoxError>>;
}

struct TransportSlot<T: Transport> {
    transport: T,
    endpoints: Vec<T::Endpoint>,
}

impl<T: Transport> Slot for TransportSlot<T> {
    fn name(&self) -> &'static str {
        self.transport.name()
    }

    fn reaches_anyone(&self) -> bool {
        TypeId::of::<T>() != TypeId::of::<()>()
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }

    fn serve(
        self: Box<Self>,
        cancel: CancellationToken,
    ) -> BoxFuture<'static, Result<(), BoxError>> {
        let Self {
            transport,
            endpoints,
        } = *self;
        async move {
            transport
                .serve(endpoints, cancel)
                .await
                .map_err(BoxError::from)
        }
        .boxed()
    }
}

/// The text a panic carried, when it carried one.
fn panic_message(panic: &(dyn Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|message| (*message).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "no message".to_owned())
}
