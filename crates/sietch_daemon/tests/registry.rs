//! The registry, driven with in-memory fake services: lifecycle order, failure isolation and the
//! health it reports.

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use futures::future::{self, BoxFuture, FutureExt as _};
use sietch_daemon::{
    Health, HealthPolicy, HealthReport, Registry, Service, ServiceError, Shutdown, Status,
};
use tokio::sync::oneshot;

const POLICY: HealthPolicy = HealthPolicy {
    interval: Duration::from_secs(1),
    timeout: Duration::from_millis(100),
};

/// What a fake service does.
#[derive(Debug, Clone, Copy)]
enum Behaviour {
    /// Runs until shutdown, and answers its health with `Up`.
    Up,
    /// Runs until shutdown, and answers its health with `Degraded`.
    Degraded,
    /// Runs until shutdown, and answers its health with `Down`.
    Down,
    /// Runs until shutdown, and never answers its health.
    Silent,
    /// Panics as soon as it runs.
    Panics,
    /// Ends with an error as soon as it runs.
    Fails,
    /// Panics when asked to run, before it returns its run.
    PanicsOnCall,
    /// Runs until shutdown, and panics when asked for its health.
    PanicsOnHealth,
}

#[derive(Debug, thiserror::Error)]
#[error("the disk is full")]
struct DiskFull;

/// The events the fake services saw, in order.
type Log = Arc<Mutex<Vec<String>>>;

#[derive(Debug)]
struct Fake {
    name: &'static str,
    behaviour: Behaviour,
    log: Log,
}

impl Fake {
    fn record(&self, event: &str) {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(format!("{event} {}", self.name));
    }
}

impl Service for Fake {
    fn name(&self) -> &'static str {
        self.name
    }

    fn run(&self, shutdown: Shutdown) -> BoxFuture<'_, Result<(), ServiceError>> {
        if matches!(self.behaviour, Behaviour::PanicsOnCall) {
            std::panic::resume_unwind(Box::new(format!("the fake {} panicked", self.name)))
        }
        async move {
            self.record("start");
            match self.behaviour {
                Behaviour::Panics => {
                    std::panic::resume_unwind(Box::new(format!("the fake {} panicked", self.name)))
                }
                Behaviour::Fails => return Err(ServiceError::new(DiskFull)),
                Behaviour::Up
                | Behaviour::Degraded
                | Behaviour::Down
                | Behaviour::Silent
                | Behaviour::PanicsOnCall
                | Behaviour::PanicsOnHealth => {}
            }
            shutdown.requested().await;
            self.record("stop");
            Ok(())
        }
        .boxed()
    }

    fn health(&self) -> BoxFuture<'_, Health> {
        match self.behaviour {
            Behaviour::Degraded => future::ready(Health::degraded("slow disk")).boxed(),
            Behaviour::Down => future::ready(Health::down("no disk")).boxed(),
            Behaviour::Silent => future::pending().boxed(),
            Behaviour::PanicsOnHealth => {
                std::panic::resume_unwind(Box::new(format!("the fake {} panicked", self.name)))
            }
            Behaviour::Up | Behaviour::Panics | Behaviour::Fails | Behaviour::PanicsOnCall => {
                future::ready(Health::up()).boxed()
            }
        }
    }
}

/// A registry with one fake service per `(name, behaviour)`, run until the returned sender fires.
struct Running {
    log: Log,
    stop: oneshot::Sender<()>,
    registry: tokio::task::JoinHandle<()>,
    health: sietch_daemon::HealthView,
}

fn run(services: &[(&'static str, Behaviour)]) -> Running {
    let log = Log::default();
    let mut registry = Registry::new(POLICY);
    for &(name, behaviour) in services {
        registry.register(Fake {
            name,
            behaviour,
            log: Arc::clone(&log),
        });
    }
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

/// Let the registry start its services and check their health at least once.
async fn settle() {
    tokio::time::sleep(POLICY.interval * 2).await;
}

fn health_of<'a>(report: &'a HealthReport, name: &str) -> Option<&'a Health> {
    report
        .services()
        .iter()
        .find(|service| service.name() == name)
        .map(sietch_daemon::ServiceHealth::health)
}

#[tokio::test(start_paused = true)]
async fn starts_in_registration_order_and_stops_in_reverse() -> anyhow::Result<()> {
    let running = run(&[
        ("first", Behaviour::Up),
        ("second", Behaviour::Up),
        ("third", Behaviour::Up),
    ]);
    settle().await;
    assert_eq!(
        running.stop().await?,
        [
            "start first",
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
async fn reports_each_service_as_it_answers() -> anyhow::Result<()> {
    let running = run(&[
        ("up", Behaviour::Up),
        ("degraded", Behaviour::Degraded),
        ("down", Behaviour::Down),
    ]);
    settle().await;
    let report = running.health.current();
    assert_eq!(health_of(&report, "up"), Some(&Health::up()));
    assert_eq!(
        health_of(&report, "degraded"),
        Some(&Health::degraded("slow disk"))
    );
    assert_eq!(health_of(&report, "down"), Some(&Health::down("no disk")));
    assert_eq!(report.status(), Status::Down);
    running.stop().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_service_that_never_answers_is_down() -> anyhow::Result<()> {
    let running = run(&[("silent", Behaviour::Silent), ("up", Behaviour::Up)]);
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
    ]);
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
    let all_up = run(&[("a", Behaviour::Up), ("b", Behaviour::Up)]);
    let one_degraded = run(&[("a", Behaviour::Up), ("b", Behaviour::Degraded)]);
    settle().await;
    assert_eq!(all_up.health.current().status(), Status::Up);
    assert_eq!(one_degraded.health.current().status(), Status::Degraded);
    all_up.stop().await?;
    one_degraded.stop().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_service_that_panics_when_asked_to_run_is_down() -> anyhow::Result<()> {
    let running = run(&[("panics", Behaviour::PanicsOnCall), ("up", Behaviour::Up)]);
    settle().await;
    let report = running.health.current();
    assert_eq!(
        health_of(&report, "panics"),
        Some(&Health::down("panicked: the fake panics panicked"))
    );
    assert_eq!(health_of(&report, "up"), Some(&Health::up()));
    running.stop().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_health_check_that_panics_is_down_and_the_registry_keeps_going() -> anyhow::Result<()> {
    let running = run(&[("panics", Behaviour::PanicsOnHealth), ("up", Behaviour::Up)]);
    settle().await;
    let report = running.health.current();
    assert_eq!(
        health_of(&report, "panics"),
        Some(&Health::down(
            "health check panicked: the fake panics panicked"
        ))
    );
    assert_eq!(health_of(&report, "up"), Some(&Health::up()));
    let log = running.stop().await?;
    assert!(log.contains(&"stop up".to_owned()), "{log:?}");
    Ok(())
}
