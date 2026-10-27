//! The daemon: registers its services and runs them until it is told to stop.

use std::{future::Future, sync::Arc};

use sietch_auth::TokenAuth;
use sietch_transport::Http;

use crate::{Config, HealthPolicy, HealthService, Registry};

/// A sietch daemon, built from its configuration.
#[derive(Debug)]
pub struct Daemon {
    config: Config,
}

impl Daemon {
    /// The daemon that `config` describes.
    #[must_use]
    pub const fn new(config: Config) -> Self {
        Self { config }
    }

    /// Run the services until `shutdown` resolves, then stop them. A service that fails is
    /// reported in the health and does not stop the daemon.
    pub async fn run(self, shutdown: impl Future<Output = ()> + Send) {
        let mut registry = Registry::new(HealthPolicy::default());
        let http = Http::new(Arc::new(TokenAuth::new(self.config.api_token)));
        registry.register(HealthService::new(
            self.config.listen,
            http,
            registry.health(),
        ));
        tracing::info!("sietch daemon running");
        registry.run(shutdown).await;
        tracing::info!("sietch daemon stopped");
    }
}
