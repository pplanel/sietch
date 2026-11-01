//! The supervisor: it runs what the registry holds. It follows the registry's plan (stop first,
//! then start in order, each once the one before is ready), starts the transports the services
//! need and mounts their routes, keeps everyone's health, and records each change of how a service
//! is running back in the registry. It owns only the running tasks.

use std::{any::Any, future::Future, panic::AssertUnwindSafe, sync::Arc, time::Duration};

use futures::future::{BoxFuture, FutureExt as _};
use sietch_common::error_chain;
use sietch_state::State;
use sietch_transport::{Http, HttpRoutes, Mounted};
use tokio::{
    sync::{mpsc, watch},
    task::JoinHandle,
    time::Instant,
};
use tokio_util::sync::CancellationToken;
use tracing::{Instrument as _, instrument::WithSubscriber as _};

use super::{
    Health, HealthReport, HealthView, Lifecycle, Mode, RegistryHandle, RegistrySnapshot, Reporter,
    ServiceContext, ServiceError, ServiceHealth, ServiceId, ServiceKind, ServiceState, Spec,
    TransportKind,
    http::HttpTransport,
    lifecycle::LifecycleState,
    service::{Erased, Report, Reported},
};

/// How the supervisor supervises: how often a service reports, when its silence counts as Down,
/// and how long the next service waits for one to get ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SupervisionPolicy {
    /// How often a running service reports its health, and how often the supervisor reads it.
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

/// The daemon's supervisor. Make it, hand out its [`health`](Self::health), then
/// [`run`](Self::run) it over the registry.
#[derive(Debug)]
pub struct Supervisor {
    policy: SupervisionPolicy,
    http: Http,
    report: watch::Sender<HealthReport>,
}

impl Supervisor {
    /// A supervisor that supervises as `policy` says and serves HTTP through `http`.
    #[must_use]
    pub fn new(policy: SupervisionPolicy, http: Http) -> Self {
        Self {
            policy,
            http,
            report: watch::Sender::new(HealthReport::default()),
        }
    }

    /// The health of the running services and transports, updated every heartbeat.
    #[must_use]
    pub fn health(&self) -> HealthView {
        HealthView::new(self.report.subscribe())
    }

    /// Run what `registry` holds, following it as it changes, until `shutdown` resolves; then
    /// stop everything, the services last started first and the transports after them. Each
    /// service gets its part of `state`. A service that fails or panics is reported, and the
    /// others keep running.
    pub async fn run<S: Spec>(
        self,
        registry: RegistryHandle<S>,
        state: State,
        shutdown: impl Future<Output = ()> + Send,
    ) {
        let (ended, mut endings) = mpsc::unbounded_channel();
        let mut changes = registry.changes();
        let mut run = Run {
            policy: self.policy,
            http: self.http,
            report: self.report,
            registry,
            state,
            ended,
            generation: 0,
            services: Vec::new(),
            transport: None,
        };
        let snapshot = Arc::clone(&changes.borrow_and_update());
        run.follow(&snapshot).await;
        let mut beats = tokio::time::interval(run.policy.heartbeat);
        tokio::pin!(shutdown);
        loop {
            tokio::select! {
                () = &mut shutdown => break,
                seen = changes.changed() => {
                    if seen.is_err() {
                        tracing::error!("the registry has stopped; stopping the services");
                        break;
                    }
                    let snapshot = Arc::clone(&changes.borrow_and_update());
                    run.follow(&snapshot).await;
                }
                Some(ending) = endings.recv() => run.ended(ending).await,
                _ = beats.tick() => run.beat().await,
            }
        }
        run.stop_all().await;
    }
}

/// The supervisor while it runs.
struct Run<S> {
    policy: SupervisionPolicy,
    http: Http,
    report: watch::Sender<HealthReport>,
    registry: RegistryHandle<S>,
    state: State,
    ended: mpsc::UnboundedSender<Ending>,
    /// The last generation given; each start gets the next.
    generation: u64,
    /// The services started and not stopped, done or not, in the order they were started.
    services: Vec<Running>,
    /// The HTTP transport, once a service needed it.
    transport: Option<Running>,
}

/// A started service, or the transport.
struct Running {
    /// The service's id; `None` for the transport.
    id: Option<ServiceId>,
    name: String,
    generation: u64,
    cancel: CancellationToken,
    reports: watch::Receiver<Reported>,
    task: JoinHandle<()>,
    /// The routes to mount once it is ready, for an HTTP service not mounted yet.
    routes: Option<HttpRoutes>,
    mounted: Option<Mounted>,
    /// How it ended, once it did.
    ended: Option<LifecycleState>,
    /// The lifecycle last recorded in the registry.
    recorded: Option<LifecycleState>,
}

/// A task that ended, and how.
struct Ending {
    id: Option<ServiceId>,
    generation: u64,
    outcome: Outcome,
}

enum Outcome {
    /// Its run returned.
    Returned { mode: Mode, cancelled: bool },
    /// Its run failed.
    Failed(String),
    /// Its run panicked.
    Panicked(String),
}

impl<S: Spec> Run<S> {
    /// Get from what runs to what `snapshot` holds.
    async fn follow(&mut self, snapshot: &RegistrySnapshot<S>) {
        let started: Vec<ServiceId> = self
            .services
            .iter()
            .filter_map(|running| running.id.clone())
            .collect();
        let plan = snapshot.plan(&started);
        if plan.is_empty() {
            return;
        }
        for id in &plan.stop {
            self.stop(id).await;
        }
        if plan.transports.contains(&TransportKind::Http) && self.transport.is_none() {
            let transport = ServiceKind::internal(HttpTransport::<S>::new(self.http.clone()));
            self.transport = Some(self.start(None, "http".to_owned(), &transport).await);
        }
        for id in &plan.start {
            let Some(entry) = snapshot.entry(id) else {
                continue;
            };
            let mut running = self
                .start(Some(id.clone()), id.to_string(), &entry.kind)
                .await;
            running.routes = entry.kind.http_routes();
            mount_if_ready(&self.http, &self.registry, &mut running).await;
            self.services.push(running);
        }
    }

    /// Start `kind`, recorded as `id`, and wait until it is ready, could not get ready, or the
    /// policy's timeout passes.
    async fn start(
        &mut self,
        id: Option<ServiceId>,
        name: String,
        kind: &ServiceKind<S>,
    ) -> Running {
        self.generation += 1;
        let generation = self.generation;
        let service = kind.service();
        let (reporter, mut reports) = Reporter::new(self.policy.heartbeat);
        let cancel = CancellationToken::new();
        // The transport has no place of its own in the state; it gets an unused one.
        let place = id.clone().unwrap_or_else(|| ServiceId::new(&name, 0));
        let body = match ServiceState::new(self.state.clone(), &place) {
            Ok(state) => {
                let registry = id
                    .as_ref()
                    .map_or_else(|| self.registry.clone(), |id| self.registry.for_service(id));
                let cx = ServiceContext {
                    reporter,
                    registry,
                    state,
                };
                runs(Arc::clone(&service), cx, cancel.clone())
            }
            Err(error) => {
                let error = std::io::Error::other(format!(
                    "no place in the runtime state: {}",
                    error_chain(&error)
                ));
                async move { Err(ServiceError::new(error)) }.boxed()
            }
        };
        let body = body.instrument(tracing::info_span!("service", %name, generation));
        let body = match service.logging().dispatch() {
            Some(dispatch) => body.with_subscriber(dispatch.clone()).boxed(),
            None => body.boxed(),
        };
        if let Some(id) = &id {
            self.registry
                .lifecycle(id, lifecycle(LifecycleState::Starting, generation))
                .await;
        }
        let task = spawn(
            body,
            id.clone(),
            generation,
            service.mode(),
            cancel.clone(),
            self.ended.clone(),
        );
        let ready = reports.wait_for(|reported| reported.report != Report::Starting);
        match tokio::time::timeout(self.policy.ready_timeout, ready).await {
            Ok(Ok(_)) => {}
            // The service's channel closed: its run ended, which its task reports.
            Ok(Err(_)) => tracing::debug!(%name, "ended before it was ready"),
            Err(_) => tracing::warn!(%name, "not ready in time; starting the next one"),
        }
        Running {
            id,
            name,
            generation,
            cancel,
            reports,
            task,
            routes: None,
            mounted: None,
            ended: None,
            recorded: Some(LifecycleState::Starting),
        }
    }

    /// Stop the service `id`: unmount its routes, cancel it and wait for it to end.
    async fn stop(&mut self, id: &ServiceId) {
        let Some(at) = self
            .services
            .iter()
            .position(|running| running.id.as_ref() == Some(id))
        else {
            return;
        };
        let mut running = self.services.remove(at);
        halt(&mut running).await;
        if running.ended.is_none() {
            running.ended = Some(LifecycleState::Stopped);
            record(&self.registry, &mut running).await;
        }
    }

    /// Stop every service, last started first, then the transport.
    async fn stop_all(&mut self) {
        while let Some(mut running) = self.services.pop() {
            halt(&mut running).await;
            if running.ended.is_none() {
                running.ended = Some(LifecycleState::Stopped);
                record(&self.registry, &mut running).await;
            }
        }
        if let Some(mut transport) = self.transport.take() {
            halt(&mut transport).await;
        }
    }

    /// A task ended: record how, unless it is an older run than the one running now.
    async fn ended(&mut self, ending: Ending) {
        let state = match ending.outcome {
            Outcome::Returned {
                cancelled: true, ..
            } => return,
            Outcome::Returned {
                mode: Mode::LongRunning,
                ..
            } => LifecycleState::Failed {
                reason: "stopped on its own".to_owned(),
            },
            Outcome::Returned { .. } => LifecycleState::Done,
            Outcome::Failed(reason) => LifecycleState::Failed {
                reason: format!("failed: {reason}"),
            },
            Outcome::Panicked(message) => LifecycleState::Failed {
                reason: format!("panicked: {message}"),
            },
        };
        let current = match &ending.id {
            None => self.transport.as_mut(),
            Some(id) => self
                .services
                .iter_mut()
                .find(|running| running.id.as_ref() == Some(id)),
        };
        let Some(running) = current.filter(|running| running.generation == ending.generation)
        else {
            tracing::debug!(
                generation = ending.generation,
                "an older run ended; ignored"
            );
            return;
        };
        running.mounted = None;
        running.routes = None;
        running.ended = Some(state);
        record(&self.registry, running).await;
    }

    /// Every heartbeat: mount what got ready, record health changes, and publish the health.
    async fn beat(&mut self) {
        for running in &mut self.services {
            mount_if_ready(&self.http, &self.registry, running).await;
            if running.ended.is_some() {
                continue;
            }
            let Report::Running(health) = running.reports.borrow().report.clone() else {
                continue;
            };
            let state = LifecycleState::Running { health };
            if running.recorded.as_ref() != Some(&state) {
                running.recorded = Some(state.clone());
                if let Some(id) = &running.id {
                    self.registry
                        .lifecycle(id, lifecycle(state, running.generation))
                        .await;
                }
            }
        }
        let now = Instant::now();
        let healths = self
            .transport
            .iter()
            .chain(&self.services)
            .map(|running| {
                ServiceHealth::new(
                    running.name.clone(),
                    health(running, now, self.policy.stale_after),
                )
            })
            .collect();
        self.report.send_replace(HealthReport::new(healths));
    }
}

/// Mount the routes of `running` once it is ready; stop it when they overlap mounted ones.
async fn mount_if_ready<S: Spec>(http: &Http, registry: &RegistryHandle<S>, running: &mut Running) {
    if running.ended.is_some() || running.routes.is_none() {
        return;
    }
    if !matches!(running.reports.borrow().report, Report::Running(_)) {
        return;
    }
    let Some(routes) = running.routes.take() else {
        return;
    };
    match http.routes().mount(routes) {
        Ok(mounted) => running.mounted = Some(mounted),
        Err(error) => {
            let reason = format!("its routes were refused: {}", error_chain(&error));
            tracing::error!(name = %running.name, %reason, "stopping a service");
            running.cancel.cancel();
            running.ended = Some(LifecycleState::Failed { reason });
            record(registry, running).await;
        }
    }
}

/// Record in the registry how `running` ended.
async fn record<S: Spec>(registry: &RegistryHandle<S>, running: &mut Running) {
    let Some(state) = running.ended.clone() else {
        return;
    };
    running.recorded = Some(state.clone());
    if let Some(id) = &running.id {
        registry
            .lifecycle(id, lifecycle(state, running.generation))
            .await;
    }
}

/// Run `service` as its mode says.
fn runs<S: Spec>(
    service: Arc<dyn Erased<S>>,
    cx: ServiceContext<S>,
    cancel: CancellationToken,
) -> BoxFuture<'static, Result<(), ServiceError>> {
    match service.mode() {
        Mode::LongRunning => service.run(cx, cancel),
        Mode::Task => {
            // Ready from the start: the next service does not wait for a task to finish.
            cx.reporter.ready();
            service.run(cx, cancel)
        }
        Mode::Every(period) => async move {
            cx.reporter.ready();
            loop {
                Arc::clone(&service).run(cx.clone(), cancel.clone()).await?;
                let last = cx.reporter.last_health().unwrap_or(Health::Up);
                if idle(period, &cx.reporter, &last, &cancel).await {
                    return Ok(());
                }
            }
        }
        .boxed(),
    }
}

/// Wait `period`, reporting `health` every heartbeat; whether `cancel` fired first.
async fn idle(
    period: Duration,
    reporter: &Reporter,
    health: &Health,
    cancel: &CancellationToken,
) -> bool {
    let until = tokio::time::sleep(period);
    tokio::pin!(until);
    let mut beats = tokio::time::interval(reporter.heartbeat());
    loop {
        tokio::select! {
            () = cancel.cancelled() => return true,
            () = &mut until => return false,
            _ = beats.tick() => reporter.health(health.clone()),
        }
    }
}

/// Spawn `body`; when it ends, say how on `ended`.
fn spawn(
    body: BoxFuture<'static, Result<(), ServiceError>>,
    id: Option<ServiceId>,
    generation: u64,
    mode: Mode,
    cancel: CancellationToken,
    ended: mpsc::UnboundedSender<Ending>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let outcome = match AssertUnwindSafe(body).catch_unwind().await {
            Ok(Ok(())) => Outcome::Returned {
                mode,
                cancelled: cancel.is_cancelled(),
            },
            Ok(Err(error)) => {
                let reason = error_chain(&error);
                tracing::error!(error = %reason, "failed");
                Outcome::Failed(reason)
            }
            Err(panic) => {
                let message = panic_message(panic.as_ref());
                tracing::error!(%message, "panicked");
                Outcome::Panicked(message)
            }
        };
        // The supervisor may be gone already, at shutdown.
        let _ = ended.send(Ending {
            id,
            generation,
            outcome,
        });
    })
}

/// Unmount, cancel and wait for the task to end.
async fn halt(running: &mut Running) {
    running.mounted = None;
    running.cancel.cancel();
    if let Err(error) = (&mut running.task).await {
        tracing::error!(name = %running.name, %error, "its task was lost");
    }
}

/// The health of `running` at `now`: how it ended, or what it last reported unless that is older
/// than `stale_after`.
fn health(running: &Running, now: Instant, stale_after: Duration) -> Health {
    if let Some(ended) = &running.ended {
        return match ended {
            LifecycleState::Done => Health::up(),
            LifecycleState::Failed { reason } => Health::down(reason.clone()),
            LifecycleState::Stopped => Health::down("stopped"),
            LifecycleState::Starting | LifecycleState::Running { .. } => Health::down("ended"),
        };
    }
    let reported = running.reports.borrow().clone();
    match reported.report {
        Report::Starting => Health::down("not ready"),
        Report::NotReady(reason) => Health::down(format!("not ready: {reason}")),
        Report::Running(_) if now - reported.at > stale_after => {
            Health::down(format!("silent for more than {stale_after:?}"))
        }
        Report::Running(health) => health,
    }
}

const fn lifecycle(state: LifecycleState, generation: u64) -> Lifecycle {
    Lifecycle { state, generation }
}

/// The text a panic carried, when it carried one.
fn panic_message(panic: &(dyn Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|message| (*message).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "no message".to_owned())
}
