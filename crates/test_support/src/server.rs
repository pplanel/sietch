//! Real servers on localhost for the tests of storage backends, from the binaries the flake puts
//! on the path. Each runs on a free port with its data in a temporary directory, and is killed
//! when dropped.

use std::{
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context as _, bail};
use tempfile::TempDir;

/// How long a server has to start accepting connections.
const STARTUP: Duration = Duration::from_secs(10);

/// A server process on localhost.
#[derive(Debug)]
pub struct LocalServer {
    child: Child,
    port: u16,
    _data: TempDir,
}

impl LocalServer {
    /// A `valkey-server` with no persistence.
    ///
    /// # Errors
    /// [`anyhow::Error`] when the binary is missing or the server does not start in time.
    pub fn valkey() -> anyhow::Result<Self> {
        Self::spawn("valkey-server", |port, data| {
            vec![
                "--port".into(),
                port.to_string(),
                "--bind".into(),
                "127.0.0.1".into(),
                "--save".into(),
                String::new(),
                "--appendonly".into(),
                "no".into(),
                "--dir".into(),
                data.display().to_string(),
            ]
        })
    }

    /// A `nats-server` with `JetStream` on.
    ///
    /// # Errors
    /// [`anyhow::Error`] when the binary is missing or the server does not start in time.
    pub fn nats() -> anyhow::Result<Self> {
        Self::spawn("nats-server", |port, data| {
            vec![
                "-a".into(),
                "127.0.0.1".into(),
                "-p".into(),
                port.to_string(),
                "-js".into(),
                "-sd".into(),
                data.display().to_string(),
            ]
        })
    }

    /// The server's address.
    #[must_use]
    pub fn address(&self) -> SocketAddr {
        SocketAddr::from((Ipv4Addr::LOCALHOST, self.port))
    }

    fn spawn(
        program: &str,
        arguments: impl FnOnce(u16, &Path) -> Vec<String>,
    ) -> anyhow::Result<Self> {
        let data = tempfile::tempdir()?;
        let port = free_port()?;
        let child = Command::new(program)
            .args(arguments(port, data.path()))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("could not start {program}; is it on the path?"))?;
        let server = Self {
            child,
            port,
            _data: data,
        };
        server.wait_until_listening(program)?;
        Ok(server)
    }

    /// Poll the port until the server accepts a connection: the process gives no other signal.
    fn wait_until_listening(&self, program: &str) -> anyhow::Result<()> {
        let started = Instant::now();
        while started.elapsed() < STARTUP {
            if TcpStream::connect(self.address()).is_ok() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(20));
        }
        bail!("{program} did not listen on {} in time", self.address())
    }
}

impl Drop for LocalServer {
    fn drop(&mut self) {
        // The process may have exited already; there is nothing more to do either way.
        if self.child.kill().is_ok() {
            let _ = self.child.wait();
        }
    }
}

/// A port nothing listens on right now.
fn free_port() -> anyhow::Result<u16> {
    Ok(TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
        .local_addr()?
        .port())
}
