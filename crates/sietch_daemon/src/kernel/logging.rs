//! Where a service's logs go: the daemon's logger, or one of the service's own, such as one that
//! hides what a person wrote.

use std::{fmt, io};

use tracing::{Dispatch, field::Field};
use tracing_subscriber::{
    EnvFilter,
    field::MakeExt as _,
    fmt::{MakeWriter, format::Writer},
};

/// A service's logger. The supervisor runs every run of the service under it; a task the service
/// spawns keeps it only through `.with_current_subscriber()`.
#[derive(Clone, Default)]
pub struct Logging(Option<Dispatch>);

impl Logging {
    /// The daemon's logger.
    #[must_use]
    pub const fn daemon() -> Self {
        Self(None)
    }

    /// The logger `dispatch`.
    #[must_use]
    pub const fn to(dispatch: Dispatch) -> Self {
        Self(Some(dispatch))
    }

    /// A logger like the daemon's, filtered by `filter` (the daemon's log filter), that writes
    /// `[redacted]` in place of the value of each field in `redacted`.
    ///
    /// # Errors
    /// [`tracing_subscriber::filter::ParseError`] when `filter` is not a valid filter.
    pub fn redacting(
        filter: &str,
        redacted: &'static [&'static str],
    ) -> Result<Self, tracing_subscriber::filter::ParseError> {
        Self::redacting_to(filter, redacted, io::stderr)
    }

    fn redacting_to<W>(
        filter: &str,
        redacted: &'static [&'static str],
        writer: W,
    ) -> Result<Self, tracing_subscriber::filter::ParseError>
    where
        W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
    {
        let fields = tracing_subscriber::fmt::format::debug_fn(
            move |writer: &mut Writer<'_>, field: &Field, value: &dyn fmt::Debug| {
                let name = field.name();
                if redacted.contains(&name) {
                    write!(writer, "{name}=[redacted]")
                } else if name == "message" {
                    write!(writer, "{value:?}")
                } else {
                    write!(writer, "{name}={value:?}")
                }
            },
        )
        .delimited(" ");
        let subscriber = tracing_subscriber::fmt()
            .with_env_filter(EnvFilter::try_new(filter)?)
            .fmt_fields(fields)
            .with_writer(writer)
            .finish();
        Ok(Self::to(Dispatch::new(subscriber)))
    }

    /// The logger to run under, when it is not the daemon's.
    pub(crate) const fn dispatch(&self) -> Option<&Dispatch> {
        self.0.as_ref()
    }
}

impl fmt::Debug for Logging {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_some() {
            "Logging(own)"
        } else {
            "Logging(daemon)"
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Clone, Default)]
    struct Captured(Arc<Mutex<Vec<u8>>>);

    impl io::Write for Captured {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0
                .lock()
                .map_err(|_| io::Error::other("poisoned"))?
                .extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Captured {
        fn text(&self) -> String {
            self.0.lock().map_or_else(
                |_| String::new(),
                |bytes| String::from_utf8_lossy(&bytes).into_owned(),
            )
        }
    }

    #[test]
    fn a_redacting_logger_hides_the_values_of_its_fields_only() -> anyhow::Result<()> {
        let captured = Captured::default();
        let writer = captured.clone();
        let logging = Logging::redacting_to("info", &["text"], move || writer.clone())?;
        let dispatch = logging
            .dispatch()
            .ok_or_else(|| anyhow::anyhow!("no logger"))?;

        tracing::dispatcher::with_default(dispatch, || {
            tracing::info!(
                text = "the secret Pedro wrote",
                agent = "liet",
                "a turn ran"
            );
        });

        let text = captured.text();
        assert!(text.contains("text=[redacted]"), "{text}");
        assert!(text.contains("agent=\"liet\""), "{text}");
        assert!(text.contains("a turn ran"), "{text}");
        assert!(!text.contains("the secret"), "{text}");
        Ok(())
    }
}
