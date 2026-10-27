//! What every transport is: something that serves the endpoints services deliver to it.

use std::{convert::Infallible, error::Error, future::Future};

use tokio_util::sync::CancellationToken;

/// A way to carry a service's communication. Services deliver an [`Endpoint`](Self::Endpoint);
/// the transport serves all of them together until it is cancelled.
pub trait Transport: Send + 'static {
    /// What a service hands this transport to serve.
    type Endpoint: Send + 'static;
    /// Why the transport stopped serving before it was cancelled.
    type Error: Error + Send + Sync + 'static;

    /// The name the transport is reported under.
    fn name(&self) -> &'static str;

    /// Serve `endpoints` until `cancel` fires.
    ///
    /// # Errors
    /// [`Self::Error`] when the transport cannot serve, or stops serving on its own.
    fn serve(
        self,
        endpoints: Vec<Self::Endpoint>,
        cancel: CancellationToken,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

/// No transport: the service is reached by no one from outside the daemon.
impl Transport for () {
    type Endpoint = ();
    type Error = Infallible;

    fn name(&self) -> &'static str {
        "none"
    }

    async fn serve(self, _endpoints: Vec<()>, cancel: CancellationToken) -> Result<(), Infallible> {
        cancel.cancelled().await;
        Ok(())
    }
}
