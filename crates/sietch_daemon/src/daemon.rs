//! The daemon: serves its transports, registers its services and supervises them until it is
//! told to stop.

use std::{future::Future, sync::Arc};

use sietch_auth::TokenAuth;
use sietch_transport::Http;

use crate::{Config, HealthService, Registry, RegistryError, SupervisionPolicy};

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
    ///
    /// # Errors
    /// [`RegistryError`] when a service needs a transport the daemon does not serve.
    pub async fn run(self, shutdown: impl Future<Output = ()> + Send) -> Result<(), RegistryError> {
        let mut registry = Registry::new(SupervisionPolicy::default());
        registry.serve(Http::new(
            self.config.listen,
            Arc::new(TokenAuth::new(self.config.api_token)),
        ));
        registry.register(HealthService::new(registry.health()))?;
        tracing::info!("sietch daemon running");
        registry.run(shutdown).await;
        tracing::info!("sietch daemon stopped");
        Ok(())
    }
}
