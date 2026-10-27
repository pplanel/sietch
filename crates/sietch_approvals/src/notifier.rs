//! How Pedro learns that something waits for him.

use std::{
    fmt,
    io::{self, Write},
    sync::{Mutex, PoisonError},
};

use futures::future::{self, BoxFuture, FutureExt as _};

use crate::Approval;

/// Alerts Pedro that an approval waits for him.
pub trait Notifier: Send + Sync + fmt::Debug {
    /// Tell Pedro that `approval` waits.
    ///
    /// # Errors
    /// [`NotifyError`] when the alert could not be delivered.
    fn notify<'a>(&'a self, approval: &'a Approval) -> BoxFuture<'a, Result<(), NotifyError>>;
}

/// Why an alert was not delivered.
#[derive(Debug, thiserror::Error)]
#[error("could not alert Pedro")]
pub struct NotifyError(#[source] io::Error);

/// Alerts on a terminal: one line per approval, on the daemon's standard error by default.
pub struct TerminalNotifier {
    out: Mutex<Box<dyn Write + Send>>,
}

impl fmt::Debug for TerminalNotifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TerminalNotifier").finish_non_exhaustive()
    }
}

impl Default for TerminalNotifier {
    fn default() -> Self {
        Self::to(Box::new(io::stderr()))
    }
}

impl TerminalNotifier {
    /// Alerts written to `out`.
    #[must_use]
    pub fn to(out: Box<dyn Write + Send>) -> Self {
        Self {
            out: Mutex::new(out),
        }
    }
}

impl Notifier for TerminalNotifier {
    fn notify<'a>(&'a self, approval: &'a Approval) -> BoxFuture<'a, Result<(), NotifyError>> {
        let mut out = self.out.lock().unwrap_or_else(PoisonError::into_inner);
        let written = writeln!(
            out,
            "sietch: {} waits for your approval ({}): {}. Why: {}",
            approval
                .agent
                .map_or_else(|| "a proposal".to_owned(), |agent| agent.to_string()),
            approval.id,
            approval.what,
            approval.why
        )
        .and_then(|()| out.flush())
        .map_err(NotifyError);
        drop(out);
        future::ready(written).boxed()
    }
}

/// Alerts kept in memory, for tests.
#[derive(Debug, Default)]
pub struct InMemoryNotifier {
    sent: Mutex<Vec<Approval>>,
}

impl InMemoryNotifier {
    /// Every approval Pedro was alerted about, in order.
    #[must_use]
    pub fn sent(&self) -> Vec<Approval> {
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Notifier for InMemoryNotifier {
    fn notify<'a>(&'a self, approval: &'a Approval) -> BoxFuture<'a, Result<(), NotifyError>> {
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(approval.clone());
        future::ready(Ok(())).boxed()
    }
}
