//! What the demo daemon's sessions already hold, as `replay` serves it: a repository explored by
//! Liet (four shell commands and a read, then a Markdown answer) and a review of Duncan's in which
//! a command failed and a write was refused.

use sietch_common::{ModelId, QueryId, SessionId, Timestamp, ToolCall, Usage};
use sietch_observability::CallRecord;

use super::cost;
use crate::client::{Outcome, Replay, SessionView, TurnEvent};

/// The histories of the demo sessions that have one, found by what the session is for.
pub(super) fn demo(sessions: &[SessionView]) -> Vec<(SessionId, Vec<Replay>)> {
    sessions
        .iter()
        .filter_map(|session| {
            let history = match session.objective.as_str() {
                "learn about iroh" => iroh(session),
                "review the failover ticket" => failover(session),
                _ => return None,
            };
            Some((session.id, history))
        })
        .collect()
}

/// A history being written: each item is stamped a little after the one before it.
struct Log<'a> {
    session: &'a SessionView,
    at: u64,
    items: Vec<Replay>,
}

impl<'a> Log<'a> {
    const fn new(session: &'a SessionView) -> Self {
        Self {
            session,
            at: session.opened_at.unix_millis() + 60_000,
            items: Vec::new(),
        }
    }

    const fn at(&self) -> Timestamp {
        Timestamp::from_unix_millis(self.at)
    }

    fn user(&mut self, text: &str) {
        self.items.push(Replay::User {
            text: text.to_owned(),
            at: self.at(),
        });
        self.at += 900;
    }

    fn event(&mut self, event: TurnEvent) {
        self.items.push(Replay::Event {
            event,
            at: self.at(),
        });
        self.at += 700;
    }

    fn text(&mut self, text: &str) {
        self.event(TurnEvent::Text {
            text: text.to_owned(),
        });
    }

    fn reasoning(&mut self, text: &str) {
        self.event(TurnEvent::Reasoning {
            text: text.to_owned(),
        });
    }

    /// A call of `name` with `input` (JSON text), and how it ended `duration_ms` later.
    fn tool(&mut self, n: u32, name: &str, input: &serde_json::Value, end: End<'_>) {
        let id = format!("toolu_{n}");
        self.event(TurnEvent::ToolStarted {
            call: ToolCall {
                id: id.clone(),
                name: name.to_owned(),
                input: input.to_string(),
            },
        });
        self.at += end.duration_ms;
        self.event(TurnEvent::ToolFinished {
            call: id,
            outcome: end.outcome,
            output: end.output.to_owned(),
            reason: end.reason.map(str::to_owned),
            duration_ms: end.duration_ms,
        });
    }

    #[allow(clippy::expect_used)] // The model id is a constant, not input.
    fn call(&mut self, model: &str, usage: Usage, pico: u64, reasoning: &str) {
        self.event(TurnEvent::Call(CallRecord {
            query: QueryId::random(),
            agent: self.session.agent,
            session: Some(self.session.id),
            at: self.at(),
            model: ModelId::parse(model).expect("a valid model id"),
            usage,
            cost: cost(pico),
            reasoning: reasoning.to_owned(),
        }));
    }

    fn done(mut self) -> Vec<Replay> {
        self.event(TurnEvent::Done);
        self.items
    }
}

/// How a call ended.
#[derive(Clone, Copy)]
struct End<'a> {
    outcome: Outcome,
    output: &'a str,
    reason: Option<&'a str>,
    duration_ms: u64,
}

const fn ran(output: &str, duration_ms: u64) -> End<'_> {
    End {
        outcome: Outcome::Ran,
        output,
        reason: None,
        duration_ms,
    }
}

const LS: &str = "total 152
drwxr-xr-x  16 pedro  staff    512 Sep 23 21:04 .
drwxr-xr-x 128 pedro  staff   4096 Nov  9 22:51 ..
drwxr-xr-x   3 pedro  staff     96 Aug 27 00:12 .config
drwxr-xr-x  12 pedro  staff    384 Oct 11 20:32 .git
drwxr-xr-x   5 pedro  staff    160 Aug 27 00:12 .github
-rw-r--r--   1 pedro  staff      8 Aug 27 00:12 .gitignore
-rw-r--r--   1 pedro  staff 109375 Aug 27 00:12 Cargo.lock
-rw-r--r--   1 pedro  staff    546 Aug 27 00:12 Cargo.toml
-rw-r--r--   1 pedro  staff  10831 Aug 27 00:12 LICENSE-APACHE
-rw-r--r--   1 pedro  staff   1048 Aug 27 00:12 LICENSE-MIT
-rw-r--r--   1 pedro  staff   2772 Aug 27 00:12 README.md
-rw-r--r--   1 pedro  staff    609 Aug 27 00:12 deny.toml
drwxr-xr-x   4 pedro  staff    128 Aug 27 00:12 examples
drwxr-xr-x   3 pedro  staff     96 Aug 27 00:12 src
---
[package]
name = \"iroh-ping\"
version = \"1.0.0\"
edition = \"2024\"
description = \"high level PING-PONG iroh protocol\"
license = \"MIT OR Apache-2.0\"
repository = \"https://github.com/n0-computer/iroh-ping\"
keywords = [\"iroh\", \"protocol\"]
rust-version = \"1.91\"

[dependencies]
anyhow = \"1.0\"
iroh = { version = \"1.0.0\", default-features = false }
iroh-metrics = \"1.0.1\"
n0-error = \"1.0.0\"

[dev-dependencies]
tokio = { version = \"1\", features = [\"full\"] }
tracing-subscriber = \"0.3\"
---
# iroh ping

A very simple iroh protocol for pinging a remote node. It's a good
example of how to build a small protocol on top of iroh.

## Running the Examples

### Quickstart Example

First, start the receiver in one terminal:

    cargo run --example quickstart receiver

then send a ping from another:

    cargo run --example quickstart sender <TICKET>";

const LIB: &str = "//! A very simple iroh protocol for pinging a remote node.

use iroh::{Endpoint, endpoint::Connection, protocol::ProtocolHandler};

/// The ALPN of the ping protocol.
pub const ALPN: &[u8] = b\"n0/ping/0\";

/// Answers every ping with a pong.
#[derive(Debug, Clone, Default)]
pub struct Ping;

impl Ping {
    /// Sends one ping over `conn` and returns how long the pong took.
    pub async fn ping(&self, endpoint: &Endpoint, conn: &Connection) -> anyhow::Result<Duration> {
        let (mut send, mut recv) = conn.open_bi().await?;
        let start = Instant::now();
        send.write_all(b\"ping\").await?;
        send.finish()?;
        recv.read_to_end(4).await?;
        Ok(start.elapsed())
    }
}";

const QUICKSTART: &str = "use iroh::{Endpoint, protocol::Router};
use iroh_ping::{ALPN, Ping};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let endpoint = Endpoint::bind().await?;
    let router = Router::builder(endpoint).accept(ALPN, Ping).spawn();
    println!(\"ticket: {}\", router.endpoint().addr());
    tokio::signal::ctrl_c().await?;
    router.shutdown().await?;
    Ok(())
}";

const ANSWER: &str = "I read the manifest, the README, the library and the examples. Here is what `iroh-ping` is.

## What it is

A small crate that implements a **PING-PONG protocol** on top of [iroh](https://iroh.computer). One node sends `ping`, the other answers `pong`, and the sender learns the round trip time.

## How it is built

1. `src/lib.rs` defines the `Ping` handler and the `ALPN` (`n0/ping/0`) that routes connections to it.
2. A sender opens a bidirectional stream with `conn.open_bi()`, writes `ping`, and times the reply.
3. The receiver registers `Ping` on an iroh `Router`, so any number of protocols can share one endpoint.

## Where to start

- `examples/quickstart.rs` runs a receiver and prints its **ticket**.
- `cargo run --example quickstart sender <TICKET>` pings it from another terminal.
- `Cargo.toml` pins `iroh` with `default-features = false`, so you choose the transports.

Want me to run the example, or go deeper into how `Router` accepts connections?";

fn iroh(session: &SessionView) -> Vec<Replay> {
    let project = session.project.display().to_string();
    let mut log = Log::new(session);
    log.user("let's explore this repository, I want to learn about iroh");
    log.reasoning(
        "The user wants to learn about iroh through this repository. Start with the layout, \
         the manifest and the README, then read the library and the examples.",
    );
    log.text("I'll start by looking at how the repository is laid out.");
    let shell = |command: &str| serde_json::json!({"command": command, "cwd": project});
    log.tool(
        1,
        "shell",
        &shell("ls -la && echo \"---\" && cat Cargo.toml && echo \"---\" && cat README.md"),
        ran(LS, 43),
    );
    log.tool(
        2,
        "shell",
        &shell("find . -name \"*.rs\" -not -path \"./target/*\""),
        ran("./examples/quickstart.rs\n./src/lib.rs", 35),
    );
    log.tool(
        3,
        "read",
        &serde_json::json!({"path": session.project.join("src/lib.rs")}),
        ran(LIB, 3),
    );
    log.tool(
        4,
        "shell",
        &shell("cat examples/quickstart.rs"),
        ran(QUICKSTART, 838),
    );
    log.tool(
        5,
        "shell",
        &shell("cat deny.toml"),
        ran("[licenses]\nallow = [\"MIT\", \"Apache-2.0\"]", 30),
    );
    log.text(ANSWER);
    log.call(
        "deepseek-v4.1-flash",
        Usage {
            input_tokens: 14_200,
            output_tokens: 1_850,
            cache_read_tokens: 9_600,
            cache_write_tokens: 0,
        },
        15_000_000_000,
        "The crate is a minimal ping-pong protocol over iroh; the examples show how to run it.",
    );
    log.done()
}

fn failover(session: &SessionView) -> Vec<Replay> {
    let project = session.project.display().to_string();
    let mut log = Log::new(session);
    log.user("review the failover ticket against ADR 0009");
    log.text("I'll read the ticket and the decision, then run the failover tests.");
    log.reasoning("The ticket claims a follower takes over in one election; the ADR says two.");
    log.tool(
        1,
        "read",
        &serde_json::json!({"path": session.project.join(".scratch/sietch/issues/15-failover.md")}),
        ran(
            "# 15: failover\n\nA follower takes over when the principal is silent for 3 beats.",
            4,
        ),
    );
    log.tool(
        2,
        "shell",
        &serde_json::json!({"command": "cargo test -p sietch_daemon failover", "cwd": project}),
        End {
            outcome: Outcome::Failed,
            output: "running 2 tests\ntest failover::one_election ... FAILED\n\
                     assertion `left == right` failed\n  left: 2\n right: 1",
            reason: Some("exit status 101"),
            duration_ms: 2_310,
        },
    );
    log.tool(
        3,
        "write",
        &serde_json::json!({"path": session.project.join("NOTES.md"), "content": "open questions"}),
        End {
            outcome: Outcome::Refused,
            output: "",
            reason: Some("the guardrails ask for approval and nobody was there to give it"),
            duration_ms: 0,
        },
    );
    log.text(
        "The ticket and ADR 0009 disagree: the test needs **two** elections, not one. \
         I could not record the open questions in `NOTES.md`; the write was refused.",
    );
    log.call(
        "claude-opus-5-5",
        Usage {
            input_tokens: 3_100,
            output_tokens: 420,
            cache_read_tokens: 22_000,
            cache_write_tokens: 0,
        },
        42_000_000_000,
        "The failing test shows the ticket's claim does not hold.",
    );
    log.done()
}
