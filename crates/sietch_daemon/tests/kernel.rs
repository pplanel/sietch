//! The kernel, driven through the registry and the supervisor with fake services: the plan, start
//! order and readiness, failure isolation, the modes, services registering services, the HTTP
//! routes, each service's logger, its record in the runtime state, and converging.

use std::{
    net::SocketAddr,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
    routing::get,
};
use serde::{Deserialize, Serialize};
use sietch_auth::InMemoryAuth;
use sietch_daemon::{
    Health, HealthReport, HealthView, HttpService, Lifecycle, LifecycleState, Logging, Mode,
    Registry, RegistryHandle, Service, ServiceContext, ServiceError, ServiceHealth, ServiceId,
    ServiceKind, Status, SupervisionPolicy, Supervisor, TransportKind,
};
use sietch_state::{Key, State};
use sietch_transport::{Http, HttpRoutes};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt as _;
use tracing::instrument::WithSubscriber as _;

const POLICY: SupervisionPolicy = SupervisionPolicy {
    heartbeat: Duration::from_secs(1),
    stale_after: Duration::from_secs(3),
    ready_timeout: Duration::from_secs(10),
};

/// The fake services' names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Name {
    A,
    B,
    C,
    Child,
}

impl Name {
    const fn as_str(self) -> &'static str {
        match self {
            Self::A => "a",
            Self::B => "b",
            Self::C => "c",
            Self::Child => "child",
        }
    }
}

/// What a fake service does once it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Behaviour {
    /// Ready at once, then Up until cancelled.
    Up,
    /// Ready only after two seconds, then Up until cancelled.
    SlowToStart,
    /// Ready at once, then Degraded until cancelled.
    Degraded,
    /// Ready at once, then never reports again.
    Silent,
    /// Panics as soon as it runs.
    Panics,
    /// Ends with an error as soon as it runs.
    Fails,
    /// A task: works a second, then ends.
    Task,
    /// Every two seconds, works a second.
    Every,
    /// Registers a child, then is Up until cancelled.
    Registers,
    /// Reached over HTTP at `/<name>`.
    Web,
    /// Spawns a task that logs, then is Up until cancelled.
    Logs,
}

/// The spec of the fake daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Spec {
    name: Name,
    behaviour: Behaviour,
}

const fn spec(name: Name, behaviour: Behaviour) -> Spec {
    Spec { name, behaviour }
}

#[derive(Debug, thiserror::Error)]
#[error("the disk is full")]
struct DiskFull;

/// What the fakes did, in order.
type Log = Arc<Mutex<Vec<String>>>;

fn record(log: &Log, event: String) {
    log.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(event);
}

#[derive(Clone)]
struct Fake {
    spec: Spec,
    log: Log,
    logging: Logging,
}

impl Fake {
    const fn name(&self) -> &'static str {
        self.spec.name.as_str()
    }

    fn note(&self, what: &str) {
        record(&self.log, format!("{what} {}", self.name()));
    }
}

impl Service for Fake {
    type Spec = Spec;

    fn name(&self) -> &'static str {
        Self::name(self)
    }

    fn mode(&self) -> Mode {
        match self.spec.behaviour {
            Behaviour::Task => Mode::Task,
            Behaviour::Every => Mode::Every(Duration::from_secs(2)),
            _ => Mode::LongRunning,
        }
    }

    fn logging(&self) -> Logging {
        self.logging.clone()
    }

    async fn run(
        &self,
        cx: ServiceContext<Spec>,
        cancel: CancellationToken,
    ) -> Result<(), ServiceError> {
        let reporter = cx.reporter;
        self.note("start");
        match self.spec.behaviour {
            Behaviour::Up | Behaviour::Web => {
                reporter.ready();
                reporter.report_until(&Health::up(), &cancel).await;
            }
            Behaviour::SlowToStart => {
                tokio::time::sleep(Duration::from_secs(2)).await;
                self.note("ready");
                reporter.ready();
                reporter.report_until(&Health::up(), &cancel).await;
            }
            Behaviour::Degraded => {
                reporter.ready();
                reporter
                    .report_until(&Health::degraded("slow disk"), &cancel)
                    .await;
            }
            Behaviour::Silent => {
                reporter.ready();
                cancel.cancelled().await;
            }
            Behaviour::Panics => {
                std::panic::resume_unwind(Box::new(format!("the fake {} panicked", self.name())))
            }
            Behaviour::Fails => return Err(ServiceError::new(DiskFull)),
            Behaviour::Task | Behaviour::Every => {
                tokio::time::sleep(Duration::from_secs(1)).await;
                self.note("end");
                return Ok(());
            }
            Behaviour::Registers => {
                cx.registry
                    .register(spec(Name::Child, Behaviour::Up))
                    .await
                    .map_err(ServiceError::new)?;
                reporter.ready();
                reporter.report_until(&Health::up(), &cancel).await;
            }
            Behaviour::Logs => {
                tokio::spawn(
                    async { tracing::info!("from the child task") }.with_current_subscriber(),
                );
                reporter.ready();
                reporter.report_until(&Health::up(), &cancel).await;
            }
        }
        self.note("stop");
        Ok(())
    }
}

impl HttpService for Fake {
    fn routes(&self) -> HttpRoutes {
        let name = self.name();
        HttpRoutes::public(
            Router::new().route(&format!("/{name}"), get(move || async move { name })),
        )
    }
}

/// A running kernel: its registry and supervisor, until [`Kernel::stop`].
struct Kernel {
    log: Log,
    registry: RegistryHandle<Spec>,
    state: State,
    http: Http,
    health: HealthView,
    stop: oneshot::Sender<()>,
    supervisor: tokio::task::JoinHandle<()>,
}

async fn kernel(specs: Vec<Spec>) -> anyhow::Result<Kernel> {
    kernel_with(specs, State::start(), Logging::daemon()).await
}

async fn kernel_with(specs: Vec<Spec>, state: State, logging: Logging) -> anyhow::Result<Kernel> {
    let log = Log::default();
    let fakes_log = Arc::clone(&log);
    let build = move |spec: &Spec| {
        let fake = Fake {
            spec: *spec,
            log: Arc::clone(&fakes_log),
            logging: logging.clone(),
        };
        if spec.behaviour == Behaviour::Web {
            ServiceKind::http(fake)
        } else {
            ServiceKind::internal(fake)
        }
    };
    let registry = Registry::boot(build, state.clone(), specs).await?;
    let http = Http::new(
        SocketAddr::from(([127, 0, 0, 1], 0)),
        Arc::new(InMemoryAuth::accepting_all()),
    );
    let supervisor = Supervisor::new(POLICY, http.clone());
    let health = supervisor.health();
    let (stop, stopped) = oneshot::channel();
    let supervisor = tokio::spawn(supervisor.run(registry.clone(), state.clone(), async {
        let _ = stopped.await;
    }));
    Ok(Kernel {
        log,
        registry,
        state,
        http,
        health,
        stop,
        supervisor,
    })
}

impl Kernel {
    fn log(&self) -> Vec<String> {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn id(&self, name: Name) -> anyhow::Result<ServiceId> {
        self.registry
            .snapshot()
            .entries()
            .iter()
            .find(|entry| entry.spec.name == name)
            .map(|entry| entry.id.clone())
            .ok_or_else(|| anyhow::anyhow!("{} is not registered", name.as_str()))
    }

    fn lifecycle(&self, id: &ServiceId) -> anyhow::Result<Option<Lifecycle>> {
        let key = Key::parse(&format!("services/{id}/lifecycle"))?;
        Ok(self
            .state
            .snapshot()
            .get(&key)?
            .map(|(lifecycle, _)| lifecycle))
    }

    async fn status(&self, path: &str) -> anyhow::Result<StatusCode> {
        let request = Request::get(path).body(Body::empty())?;
        Ok(self.http.dispatcher().oneshot(request).await?.status())
    }

    async fn stop(self) -> anyhow::Result<Vec<String>> {
        let _ = self.stop.send(());
        self.supervisor.await?;
        let log = self.log.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(log.clone())
    }
}

/// Let the supervisor start its services and read their health a few times.
async fn settle() {
    tokio::time::sleep(POLICY.heartbeat * 5).await;
}

fn health_of<'a>(report: &'a HealthReport, name: &str) -> Option<&'a Health> {
    report
        .services()
        .iter()
        .find(|service| service.name() == name)
        .map(ServiceHealth::health)
}

#[tokio::test(start_paused = true)]
async fn the_plan_starts_what_is_registered_and_stops_what_is_gone() -> anyhow::Result<()> {
    let registry = Registry::boot(
        |spec: &Spec| {
            let fake = Fake {
                spec: *spec,
                log: Log::default(),
                logging: Logging::daemon(),
            };
            if spec.behaviour == Behaviour::Web {
                ServiceKind::http(fake)
            } else {
                ServiceKind::internal(fake)
            }
        },
        State::start(),
        vec![
            spec(Name::A, Behaviour::Up),
            spec(Name::B, Behaviour::Web),
            spec(Name::A, Behaviour::Degraded),
        ],
    )
    .await?;
    let ids: Vec<ServiceId> = registry
        .snapshot()
        .entries()
        .iter()
        .map(|entry| entry.id.clone())
        .collect();
    let names: Vec<&str> = ids.iter().map(ServiceId::as_str).collect();
    assert_eq!(
        names,
        ["a#1", "b#1", "a#2"],
        "ids are given by name, numbered"
    );

    let from_nothing = registry.snapshot().plan(&[]);
    assert_eq!(from_nothing.start, ids, "started in the order registered");
    assert_eq!(from_nothing.stop, []);
    assert_eq!(
        from_nothing.transports.into_iter().collect::<Vec<_>>(),
        [TransportKind::Http]
    );

    assert!(registry.snapshot().plan(&ids).is_empty(), "nothing changed");

    registry.deregister(&ids[0]).await?;
    registry.deregister(&ids[1]).await?;
    let after = registry.snapshot().plan(&ids);
    assert_eq!(
        after.stop,
        [ids[1].clone(), ids[0].clone()],
        "last started first"
    );
    assert_eq!(after.start, []);
    assert!(
        after.transports.is_empty(),
        "no service needs HTTP any more"
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn starts_each_service_once_the_one_before_is_ready_and_stops_in_reverse()
-> anyhow::Result<()> {
    let kernel = kernel(vec![
        spec(Name::A, Behaviour::Up),
        spec(Name::B, Behaviour::SlowToStart),
        spec(Name::C, Behaviour::Up),
    ])
    .await?;
    settle().await;
    let log = kernel.stop().await?;
    assert_eq!(
        log,
        [
            "start a", "start b", "ready b", "start c", "stop c", "stop b", "stop a"
        ]
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn keeps_what_each_service_reports_and_the_worst_is_the_aggregate() -> anyhow::Result<()> {
    let kernel = kernel(vec![
        spec(Name::A, Behaviour::Up),
        spec(Name::B, Behaviour::Degraded),
    ])
    .await?;
    settle().await;
    let report = kernel.health.current();
    assert_eq!(health_of(&report, "a#1"), Some(&Health::Up));
    assert_eq!(
        health_of(&report, "b#1"),
        Some(&Health::degraded("slow disk"))
    );
    assert_eq!(report.status(), Status::Degraded);
    kernel.stop().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_service_that_goes_silent_is_down() -> anyhow::Result<()> {
    let kernel = kernel(vec![spec(Name::A, Behaviour::Silent)]).await?;
    settle().await;
    let report = kernel.health.current();
    let health = health_of(&report, "a#1").cloned();
    assert!(matches!(health, Some(Health::Down(reason)) if reason.contains("silent")));
    kernel.stop().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_service_that_panics_or_fails_is_down_and_the_others_keep_running() -> anyhow::Result<()>
{
    let kernel = kernel(vec![
        spec(Name::A, Behaviour::Panics),
        spec(Name::B, Behaviour::Fails),
        spec(Name::C, Behaviour::Up),
    ])
    .await?;
    settle().await;
    let report = kernel.health.current();
    let a = health_of(&report, "a#1").cloned();
    let b = health_of(&report, "b#1").cloned();
    assert!(matches!(a, Some(Health::Down(reason)) if reason.contains("panicked")));
    assert!(matches!(b, Some(Health::Down(reason)) if reason.contains("the disk is full")));
    assert_eq!(health_of(&report, "c#1"), Some(&Health::Up));
    let a = kernel.id(Name::A)?;
    assert!(matches!(
        kernel.lifecycle(&a)?.map(|lifecycle| lifecycle.state),
        Some(LifecycleState::Failed { reason }) if reason.contains("panicked")
    ));
    kernel.stop().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_task_runs_once_and_is_done() -> anyhow::Result<()> {
    let kernel = kernel(vec![spec(Name::A, Behaviour::Task)]).await?;
    settle().await;
    settle().await;
    assert_eq!(kernel.log(), ["start a", "end a"], "never run again");
    let report = kernel.health.current();
    assert_eq!(health_of(&report, "a#1"), Some(&Health::Up));
    let a = kernel.id(Name::A)?;
    assert_eq!(
        kernel.lifecycle(&a)?.map(|lifecycle| lifecycle.state),
        Some(LifecycleState::Done)
    );
    kernel.stop().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn an_every_service_runs_again_after_each_run_without_overlap() -> anyhow::Result<()> {
    let kernel = kernel(vec![spec(Name::A, Behaviour::Every)]).await?;
    // Runs of a second, two seconds apart: at 0-1, 3-4, 6-7 and 9-10.
    tokio::time::sleep(Duration::from_millis(10_500)).await;
    let log = kernel.log();
    assert_eq!(
        log,
        [
            "start a", "end a", "start a", "end a", "start a", "end a", "start a", "end a"
        ]
    );
    let report = kernel.health.current();
    assert_eq!(
        health_of(&report, "a#1"),
        Some(&Health::Up),
        "Up between runs"
    );
    kernel.stop().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_service_that_registers_another_gets_it_started() -> anyhow::Result<()> {
    let kernel = kernel(vec![spec(Name::A, Behaviour::Registers)]).await?;
    settle().await;
    let snapshot = kernel.registry.snapshot();
    let child = snapshot
        .entries()
        .iter()
        .find(|entry| entry.spec.name == Name::Child)
        .ok_or_else(|| anyhow::anyhow!("the child was not registered"))?;
    assert_eq!(child.registered_by, Some(kernel.id(Name::A)?));
    assert!(kernel.log().contains(&"start child".to_owned()));
    assert_eq!(
        health_of(&kernel.health.current(), "child#1"),
        Some(&Health::Up)
    );
    kernel.stop().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn deregistering_a_service_stops_it_and_forgets_its_state() -> anyhow::Result<()> {
    let kernel = kernel(vec![
        spec(Name::A, Behaviour::Up),
        spec(Name::B, Behaviour::Up),
    ])
    .await?;
    settle().await;
    let a = kernel.id(Name::A)?;
    assert!(kernel.lifecycle(&a)?.is_some());

    assert!(kernel.registry.deregister(&a).await?);
    settle().await;

    assert!(kernel.log().contains(&"stop a".to_owned()));
    assert!(!kernel.log().contains(&"stop b".to_owned()));
    assert_eq!(health_of(&kernel.health.current(), "a#1"), None);
    let spec_key = Key::parse(&format!("services/{a}/spec"))?;
    assert!(kernel.state.snapshot().get::<Spec>(&spec_key)?.is_none());
    assert!(kernel.lifecycle(&a)?.is_none());
    kernel.stop().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn routes_are_mounted_once_ready_and_unmounted_when_stopped() -> anyhow::Result<()> {
    let kernel = kernel(vec![spec(Name::A, Behaviour::Web)]).await?;
    settle().await;
    assert_eq!(kernel.status("/a").await?, StatusCode::OK);
    assert_eq!(
        health_of(&kernel.health.current(), "http"),
        Some(&Health::Up),
        "the HTTP transport started for it"
    );

    let a = kernel.id(Name::A)?;
    kernel.registry.deregister(&a).await?;
    settle().await;

    // No route answers now; the caller has no token, so it is refused like a protected path.
    assert_eq!(kernel.status("/a").await?, StatusCode::UNAUTHORIZED);
    kernel.stop().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn the_running_lifecycle_is_recorded_in_the_runtime_state() -> anyhow::Result<()> {
    let kernel = kernel(vec![spec(Name::A, Behaviour::Degraded)]).await?;
    settle().await;
    let a = kernel.id(Name::A)?;
    let lifecycle = kernel
        .lifecycle(&a)?
        .ok_or_else(|| anyhow::anyhow!("no lifecycle recorded"))?;
    assert_eq!(
        lifecycle.state,
        LifecycleState::Running {
            health: Health::degraded("slow disk")
        }
    );
    let spec_key = Key::parse(&format!("services/{a}/spec"))?;
    assert_eq!(
        kernel
            .state
            .snapshot()
            .get::<Spec>(&spec_key)?
            .map(|(spec, _)| spec),
        Some(spec(Name::A, Behaviour::Degraded))
    );
    let registry = kernel.registry.clone();
    kernel.stop().await?;
    // Stopped is recorded when the supervisor stops it.
    tokio::time::sleep(Duration::from_millis(10)).await;
    let stopped = registry
        .snapshot()
        .entries()
        .iter()
        .find(|entry| entry.id == a)
        .and_then(|entry| entry.lifecycle.clone())
        .map(|lifecycle| lifecycle.state);
    assert_eq!(stopped, Some(LifecycleState::Stopped));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn converging_stops_what_the_leader_does_not_run_and_starts_what_it_does()
-> anyhow::Result<()> {
    let kernel = kernel(vec![
        spec(Name::A, Behaviour::Up),
        spec(Name::B, Behaviour::Up),
    ])
    .await?;
    settle().await;

    kernel
        .registry
        .converge(vec![
            spec(Name::B, Behaviour::Up),
            spec(Name::C, Behaviour::Up),
        ])
        .await?;
    settle().await;

    let log = kernel.stop().await?;
    assert_eq!(
        log,
        [
            "start a", "start b", "stop a", "start c", "stop c", "stop b"
        ],
        "b kept running throughout"
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn booting_restores_the_services_kept_in_the_state_after_the_base() -> anyhow::Result<()> {
    let state = State::start();
    let first = kernel_with(
        vec![
            spec(Name::A, Behaviour::Up),
            spec(Name::Child, Behaviour::Up),
        ],
        state.clone(),
        Logging::daemon(),
    )
    .await?;
    first.stop().await?;

    let second = kernel_with(
        vec![spec(Name::B, Behaviour::Up), spec(Name::A, Behaviour::Up)],
        state,
        Logging::daemon(),
    )
    .await?;
    let specs: Vec<Spec> = second
        .registry
        .snapshot()
        .entries()
        .iter()
        .map(|entry| entry.spec)
        .collect();
    assert_eq!(
        specs,
        [
            spec(Name::B, Behaviour::Up),
            spec(Name::A, Behaviour::Up),
            spec(Name::Child, Behaviour::Up),
        ],
        "the base first, then what the state kept, each once"
    );
    second.stop().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_service_logs_through_its_own_logger_even_from_a_task_it_spawns() -> anyhow::Result<()> {
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .finish();
    let logging = Logging::to(tracing::Dispatch::new(subscriber));
    let kernel = kernel_with(
        vec![spec(Name::A, Behaviour::Logs)],
        State::start(),
        logging,
    )
    .await?;
    settle().await;
    let text = captured.text();
    assert!(text.contains("from the child task"), "{text}");
    kernel.stop().await?;
    Ok(())
}

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Captured {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap_or_else(PoisonError::into_inner)).into_owned()
    }
}
