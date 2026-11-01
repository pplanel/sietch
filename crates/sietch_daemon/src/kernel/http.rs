//! The HTTP transport's base service: it holds the daemon's one listener, and the routes of the
//! HTTP services are mounted on it while they run.

use std::marker::PhantomData;

use sietch_transport::Http;
use tokio_util::sync::CancellationToken;

use super::{Health, Service, ServiceContext, ServiceError, Spec};

/// Serves HTTP on the daemon's listener. The supervisor starts it when a service to run is
/// reached over HTTP; it is not registered.
pub struct HttpTransport<S> {
    http: Http,
    spec: PhantomData<fn() -> S>,
}

impl<S> HttpTransport<S> {
    pub const fn new(http: Http) -> Self {
        Self {
            http,
            spec: PhantomData,
        }
    }
}

impl<S: Spec> Service for HttpTransport<S> {
    type Spec = S;

    fn name(&self) -> &'static str {
        "http"
    }

    async fn run(
        &self,
        cx: ServiceContext<S>,
        cancel: CancellationToken,
    ) -> Result<(), ServiceError> {
        cx.reporter.ready();
        let up = Health::up();
        let listening = self.http.clone().listen(cancel.clone());
        tokio::pin!(listening);
        tokio::select! {
            served = &mut listening => served.map_err(ServiceError::new),
            // Cancelled: let the listener finish its graceful shutdown.
            () = cx.reporter.report_until(&up, &cancel) => {
                listening.await.map_err(ServiceError::new)
            }
        }
    }
}
