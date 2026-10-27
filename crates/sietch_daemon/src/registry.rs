//! Where the services are registered: it starts them, stops them and polls their health.

use std::{
    any::Any,
    future::Future,
    panic::AssertUnwindSafe,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use futures::future::{self, FutureExt as _};
use sietch_common::error_chain;
use tokio::{sync::watch, task::JoinHandle};

use crate::{
    Health, Service, Shutdown,
    health::{HealthReport, HealthView, ServiceHealth},
};

/// How often the registry asks each service for its health, and how long it waits for the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HealthPolicy {
    /// The time between two rounds of health checks.
    pub interval: Duration,
    /// How long a service has to answer; no answer in time counts as Down.
    pub timeout: Duration,
}

impl Default for HealthPolicy {
    fn default() -> Self {
        Self {
            interval: Duration::from_secs(10),
            timeout: Duration::from_secs(2),
        }
    }
}

/// The services of a daemon. Registered ones start in registration order, stop in reverse, and
/// are polled for their health while they run.
#[derive(Debug)]
pub struct Registry {
    policy: HealthPolicy,
    entries: Vec<Entry>,
    report: watch::Sender<HealthReport>,
}

/// A registered service and, once its run has ended before its shutdown, why.
#[derive(Debug)]
struct Entry {
    service: Arc<dyn Service>,
    ended: Arc<Mutex<Option<Health>>>,
}

/// A started service: how to stop it and the task running it.
struct Started {
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl Registry {
    /// An empty registry that polls health as `policy` says.
    #[must_use]
    pub fn new(policy: HealthPolicy) -> Self {
        Self {
            policy,
            entries: Vec::new(),
            report: watch::Sender::new(HealthReport::default()),
        }
    }

    /// Add `service`, to start after the ones already registered.
    pub fn register(&mut self, service: impl Service + 'static) {
        self.entries.push(Entry {
            service: Arc::new(service),
            ended: Arc::default(),
        });
    }

    /// The health of the registered services, updated after every round of checks.
    #[must_use]
    pub fn health(&self) -> HealthView {
        HealthView::new(self.report.subscribe())
    }

    /// Start every service, poll their health until `shutdown` resolves, then stop them in
    /// reverse order. A service that panics or fails is reported Down; the others keep running.
    pub async fn run(self, shutdown: impl Future<Output = ()> + Send) {
        let started: Vec<Started> = self.entries.iter().map(Entry::start).collect();
        tokio::select! {
            () = shutdown => {}
            () = self.poll_health() => {}
        }
        for (entry, started) in self.entries.iter().zip(started).rev() {
            started.stop.send_replace(true);
            if let Err(error) = started.task.await {
                tracing::error!(service = entry.service.name(), %error, "the service task was lost");
            }
        }
    }

    /// Check every service's health each interval, forever.
    async fn poll_health(&self) {
        let mut rounds = tokio::time::interval(self.policy.interval);
        loop {
            rounds.tick().await;
            let checks = self
                .entries
                .iter()
                .map(|entry| entry.check(self.policy.timeout));
            let services = future::join_all(checks).await;
            self.report.send_replace(HealthReport::new(services));
        }
    }
}

impl Entry {
    /// Spawn the service's run; when it ends before its shutdown, record why.
    fn start(&self) -> Started {
        let (stop, shutdown) = Shutdown::new();
        let service = Arc::clone(&self.service);
        let ended = Arc::clone(&self.ended);
        let task = tokio::spawn(async move {
            // `run` is called inside the guarded future, so a panic before it returns its run is
            // caught too.
            let outcome = AssertUnwindSafe(async { service.run(shutdown).await })
                .catch_unwind()
                .await;
            let health = match outcome {
                Ok(Ok(())) => Health::down("stopped"),
                Ok(Err(error)) => {
                    tracing::error!(service = service.name(), error = %error_chain(&error), "the service failed");
                    Health::down(format!("failed: {}", error_chain(&error)))
                }
                Err(panic) => {
                    let message = panic_message(panic.as_ref());
                    tracing::error!(service = service.name(), %message, "the service panicked");
                    Health::down(format!("panicked: {message}"))
                }
            };
            *ended.lock().unwrap_or_else(PoisonError::into_inner) = Some(health);
        });
        Started { stop, task }
    }

    /// The service's health: why it ended, or its own answer within `timeout`. A health check
    /// that panics counts as Down and does not stop the registry.
    async fn check(&self, timeout: Duration) -> ServiceHealth {
        let ended = self
            .ended
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let name = self.service.name();
        if let Some(health) = ended {
            return ServiceHealth::new(name, health);
        }
        let answer = AssertUnwindSafe(async { self.service.health().await }).catch_unwind();
        let health = match tokio::time::timeout(timeout, answer).await {
            Ok(Ok(health)) => health,
            Ok(Err(panic)) => {
                let message = panic_message(panic.as_ref());
                tracing::error!(service = name, %message, "the health check panicked");
                Health::down(format!("health check panicked: {message}"))
            }
            Err(_) => Health::down(format!("no answer within {timeout:?}")),
        };
        ServiceHealth::new(name, health)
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
