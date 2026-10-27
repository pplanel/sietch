//! The registry, driven with in-memory fake services and transports: start order, readiness,
//! failure isolation and the health it keeps.

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use sietch_daemon::{
    Health, HealthReport, HealthView, Registry, Service, ServiceError, ServiceHealth, Status,
    SupervisionPolicy, Supervisor,
};
use sietch_transport::Transport;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

const POLICY: SupervisionPolicy = SupervisionPolicy {
    heartbeat: Duration::from_secs(1),
    stale_after: Duration::from_secs(3),
    ready_timeout: Duration::from_secs(10),
};

/// What a fake service does once it runs.
#[derive(Debug, Clone, Copy)]
enum Behaviour {
    /// Ready at once, then Up until cancelled.
    Up,
    /// Ready only after two seconds, then Up until cancelled.
    SlowToStart,
    /// Ready at once, then Degraded until cancelled.
    Degraded,
    /// Says it could not get ready, then waits to be cancelled.
    NotReady,
    /// Ready at once, then never reports again.
    Silent,
    /// Panics as soon as it runs.
    Panics,
    /// Ends with an error as soon as it runs.
    Fails,
}

#[derive(Debug, thiserror::Error)]
#[error("the disk is full")]
struct DiskFull;

/// What the fakes saw, in order.
type Log = Arc<Mutex<Vec<String>>>;

fn record(log: &Log, event: String) {
    log.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(event);
}

struct Fake {
    name: &'static str,
    behaviour: Behaviour,
    log: Log,
}

impl Service for Fake {
    type Transport = ();

    fn name(&self) -> &'static str {
        self.name
    }

    fn endpoint(&self) {}

    async fn run(
        &self,
        supervisor: Supervisor,
        cancel: CancellationToken,
    ) -> Result<(), ServiceError> {
        record(&self.log, format!("start {}", self.name));
        match self.behaviour {
            Behaviour::Up => {
                supervisor.ready();
                supervisor.report_until(&Health::up(), &cancel).await;
            }
            Behaviour::SlowToStart => {
                tokio::time::sleep(Duration::from_secs(2)).await;
                record(&self.log, format!("ready {}", self.name));
                supervisor.ready();
                supervisor.report_until(&Health::up(), &cancel).await;
            }
            Behaviour::Degraded => {
                supervisor.ready();
                supervisor
                    .report_until(&Health::degraded("slow disk"), &cancel)
                    .await;
            }
            Behaviour::NotReady => {
                supervisor.not_ready("no disk");
                cancel.cancelled().await;
            }
            Behaviour::Silent => {
                supervisor.ready();
                cancel.cancelled().await;
            }
            Behaviour::Panics => {
                std::panic::resume_unwind(Box::new(format!("the fake {} panicked", self.name)))
            }
            Behaviour::Fails => return Err(ServiceError::new(DiskFull)),
        }
        record(&self.log, format!("stop {}", self.name));
        Ok(())
    }
}

/// A transport that records the endpoints it was handed, and then serves or fails.
struct Recording {
    log: Log,
    fails: bool,
}

impl Transport for Recording {
    type Endpoint = &'static str;
    type Error = DiskFull;

    fn name(&self) -> &'static str {
        "recording"
    }

    async fn serve(
        self,
        endpoints: Vec<&'static str>,
        cancel: CancellationToken,
    ) -> Result<(), DiskFull> {
        record(&self.log, format!("serve {}", endpoints.join(", ")));
        if self.fails {
            return Err(DiskFull);
        }
        cancel.cancelled().await;
        Ok(())
    }
}

/// A service reached through [`Recording`]; its endpoint is its name.
struct Reached(&'static str);

impl Service for Reached {
    type Transport = Recording;

    fn name(&self) -> &'static str {
        self.0
    }

    fn endpoint(&self) -> &'static str {
        self.0
    }
}

/// A registry running until [`Running::stop`].
struct Running {
    log: Log,
    stop: oneshot::Sender<()>,
    registry: tokio::task::JoinHandle<()>,
    health: HealthView,
}

fn run(services: &[(&'static str, Behaviour)]) -> anyhow::Result<Running> {
    let log = Log::default();
    let mut registry = Registry::new(POLICY);
    for &(name, behaviour) in services {
        registry.register(Fake {
            name,
            behaviour,
            log: Arc::clone(&log),
        })?;
    }
    Ok(start(registry, log))
}

fn start(registry: Registry, log: Log) -> Running {
    let health = registry.health();
    let (stop, stopped) = oneshot::channel();
    let registry = tokio::spawn(registry.run(async {
        let _ = stopped.await;
    }));
    Running {
        log,
        stop,
        registry,
        health,
    }
}

impl Running {
    async fn stop(self) -> anyhow::Result<Vec<String>> {
        let _ = self.stop.send(());
        self.registry.await?;
        let log = self.log.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(log.clone())
    }
}

/// Let the registry start its services and read their health a few times.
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
async fn starts_each_service_once_the_one_before_is_ready_and_stops_in_reverse()
-> anyhow::Result<()> {
    let running = run(&[
        ("first", Behaviour::SlowToStart),
        ("second", Behaviour::Up),
        ("third", Behaviour::Up),
    ])?;
    settle().await;
    assert_eq!(
        running.stop().await?,
        [
            "start first",
            "ready first",
            "start second",
            "start third",
            "stop third",
            "stop second",
            "stop first"
        ]
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn keeps_what_each_service_reports() -> anyhow::Result<()> {
    let running = run(&[
        ("up", Behaviour::Up),
        ("degraded", Behaviour::Degraded),
        ("not ready", Behaviour::NotReady),
    ])?;
    settle().await;
    let report = running.health.current();
    assert_eq!(health_of(&report, "up"), Some(&Health::up()));
    assert_eq!(
        health_of(&report, "degraded"),
        Some(&Health::degraded("slow disk"))
    );
    assert_eq!(
        health_of(&report, "not ready"),
        Some(&Health::down("not ready: no disk"))
    );
    assert_eq!(report.status(), Status::Down);
    running.stop().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_service_that_goes_silent_is_down() -> anyhow::Result<()> {
    let running = run(&[("silent", Behaviour::Silent), ("up", Behaviour::Up)])?;
    settle().await;
    let report = running.health.current();
    assert_eq!(
        health_of(&report, "silent").map(Health::status),
        Some(Status::Down)
    );
    assert_eq!(health_of(&report, "up"), Some(&Health::up()));
    running.stop().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_service_that_panics_or_fails_is_down_and_the_others_keep_running() -> anyhow::Result<()>
{
    let running = run(&[
        ("panics", Behaviour::Panics),
        ("fails", Behaviour::Fails),
        ("up", Behaviour::Up),
    ])?;
    settle().await;
    let report = running.health.current();
    assert_eq!(
        health_of(&report, "panics"),
        Some(&Health::down("panicked: the fake panics panicked"))
    );
    assert_eq!(
        health_of(&report, "fails"),
        Some(&Health::down("failed: the disk is full"))
    );
    assert_eq!(health_of(&report, "up"), Some(&Health::up()));
    let log = running.stop().await?;
    assert!(log.contains(&"stop up".to_owned()), "{log:?}");
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn the_aggregate_is_the_worst_answer() -> anyhow::Result<()> {
    let all_up = run(&[("a", Behaviour::Up), ("b", Behaviour::Up)])?;
    let one_degraded = run(&[("a", Behaviour::Up), ("b", Behaviour::Degraded)])?;
    settle().await;
    assert_eq!(all_up.health.current().status(), Status::Up);
    assert_eq!(one_degraded.health.current().status(), Status::Degraded);
    all_up.stop().await?;
    one_degraded.stop().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_transport_serves_the_endpoints_of_the_services_that_chose_it() -> anyhow::Result<()> {
    let log = Log::default();
    let mut registry = Registry::new(POLICY);
    registry.serve(Recording {
        log: Arc::clone(&log),
        fails: false,
    });
    registry.register(Reached("a"))?;
    registry.register(Reached("b"))?;
    let running = start(registry, log);
    settle().await;
    let report = running.health.current();
    assert_eq!(health_of(&report, "recording"), Some(&Health::up()));
    assert_eq!(running.stop().await?, ["serve a, b"]);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_transport_that_fails_is_down_and_the_services_keep_running() -> anyhow::Result<()> {
    let log = Log::default();
    let mut registry = Registry::new(POLICY);
    registry.serve(Recording {
        log: Arc::clone(&log),
        fails: true,
    });
    registry.register(Reached("a"))?;
    let running = start(registry, log);
    settle().await;
    let report = running.health.current();
    assert_eq!(
        health_of(&report, "recording"),
        Some(&Health::down("failed: the disk is full"))
    );
    assert_eq!(health_of(&report, "a"), Some(&Health::up()));
    running.stop().await?;
    Ok(())
}

#[test]
fn a_service_whose_transport_is_not_served_is_refused() {
    let mut registry = Registry::new(POLICY);
    assert!(registry.register(Reached("a")).is_err());
}
