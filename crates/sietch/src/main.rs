//! `sietch`: starts the daemon and serves the HTTP API until interrupted, or manages the
//! identity of the agents.

use std::{path::PathBuf, sync::Arc};

use anyhow::Context as _;
use clap::{Parser, Subcommand};
use sietch::{Config, Directories, log_filter};
use sietch_agents::FreeAgent;
use sietch_auth::TokenAuth;
use sietch_common::{AgentId, SystemClock};
use sietch_context::Context;
use sietch_daemon::{Daemon, Served};
use sietch_history::LocalHistory;
use sietch_identity::{Identity, Import, LocalIdentityStore};
use sietch_model::AnthropicModel;
use sietch_observability::{LocalLedger, Observability};
use sietch_secrets::KeyFiles;
use sietch_transport::router;

/// The sietch daemon: the body where Liet, Duncan and Thufir live.
#[derive(Debug, Parser)]
#[command(version, args_conflicts_with_subcommands = true)]
struct Cli {
    /// Serve only this agent. Without it the daemon serves every agent whose identity it can open.
    #[arg(long = "as", value_name = "AGENT")]
    only: Option<AgentId>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Create the key of an agent. Never replaces an existing key.
    Keygen { agent: AgentId },
    /// Bring an agent's `self.md` and `moments.md` into its identity storage, encrypted. Done once
    /// per agent, with the agent's key already created.
    Import {
        agent: AgentId,
        /// Today's `self.md`.
        #[arg(long)]
        self_file: PathBuf,
        /// Today's `moments.md`.
        #[arg(long)]
        moments_file: PathBuf,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_env_filter(log_filter().context("could not configure logging")?)
        .init();
    match cli.command {
        Some(Command::Keygen { agent }) => keygen(agent).await,
        Some(Command::Import {
            agent,
            self_file,
            moments_file,
        }) => import(agent, self_file, moments_file).await,
        None => serve(cli.only).await,
    }
}

/// The identity storage under `directories`: encrypted files, opened with the agents' key files.
fn local_identity(directories: &Directories) -> Identity {
    Identity::new(
        Arc::new(LocalIdentityStore::new(
            directories.data_dir.join("identity"),
        )),
        Arc::new(KeyFiles::new(&directories.keys_dir)),
    )
}

async fn keygen(agent: AgentId) -> anyhow::Result<()> {
    let directories = Directories::from_env()
        .await
        .context("could not configure the daemon")?;
    KeyFiles::new(&directories.keys_dir)
        .generate(agent)
        .await
        .with_context(|| format!("could not create the key of {agent}"))?;
    tracing::info!(%agent, keys_dir = %directories.keys_dir.display(), "created the key");
    Ok(())
}

async fn import(agent: AgentId, self_file: PathBuf, moments_file: PathBuf) -> anyhow::Result<()> {
    let directories = Directories::from_env()
        .await
        .context("could not configure the daemon")?;
    let read = |path: PathBuf| async move {
        tokio::fs::read_to_string(&path)
            .await
            .with_context(|| format!("could not read {}", path.display()))
    };
    let import = Import {
        core: read(self_file).await?,
        diary: read(moments_file).await?,
    };
    local_identity(&directories)
        .import(agent, import)
        .await
        .with_context(|| format!("could not import the identity of {agent}"))?;
    tracing::info!(%agent, "imported the identity");
    Ok(())
}

async fn serve(only: Option<AgentId>) -> anyhow::Result<()> {
    let config = Config::from_env()
        .await
        .context("could not configure the daemon")?;
    let data_dir = &config.directories.data_dir;
    tokio::fs::create_dir_all(data_dir)
        .await
        .with_context(|| format!("could not create {}", data_dir.display()))?;
    let identity = local_identity(&config.directories);
    let served = Served::resolve(&identity, only)
        .await
        .context("could not decide which agents to serve")?;
    let history = LocalHistory::open(data_dir.join("history.jsonl")).await?;
    let ledger = LocalLedger::open(data_dir.join("ledger.jsonl")).await?;
    let model = AnthropicModel::new(
        &config.anthropic_api_key,
        config.model.id.clone(),
        config.model.max_tokens.get(),
    );
    let agent = FreeAgent::new(
        Context::new(identity),
        Arc::new(model),
        Arc::new(history),
        Observability::new(config.prices, Arc::new(ledger)),
        Arc::new(SystemClock),
    );
    let agents: Vec<_> = served.agents().collect();
    let app = router(
        Arc::new(TokenAuth::new(config.api_token)),
        Daemon::new(agent, served),
    );

    let listener = tokio::net::TcpListener::bind(config.listen)
        .await
        .with_context(|| format!("could not listen on {}", config.listen))?;
    tracing::info!(listen = %config.listen, model = %config.model.id, ?agents, "sietch daemon serving");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown())
        .await
        .context("the HTTP server failed")
}

/// Resolves on Ctrl-C. If the signal cannot be listened for, the daemon stops rather than run
/// without a way to stop it cleanly.
async fn shutdown() {
    if let Err(error) = tokio::signal::ctrl_c().await {
        tracing::error!(%error, "could not listen for Ctrl-C; shutting down");
    }
    tracing::info!("sietch daemon stopping");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn started_with_as_it_serves_that_one_agent() {
        let cli = Cli::try_parse_from(["sietch", "--as", "liet"]).unwrap();
        assert_eq!(cli.only, Some(AgentId::Liet));
        assert!(cli.command.is_none());
    }

    #[test]
    fn started_with_nothing_it_serves_every_agent_it_can() {
        let cli = Cli::try_parse_from(["sietch"]).unwrap();
        assert_eq!(cli.only, None);
        assert!(cli.command.is_none());
    }

    #[test]
    fn a_name_that_is_not_an_agent_is_refused() {
        assert!(Cli::try_parse_from(["sietch", "--as", "paul"]).is_err());
        assert!(Cli::try_parse_from(["sietch", "keygen", "paul"]).is_err());
    }

    #[test]
    fn as_cannot_be_combined_with_a_subcommand() {
        assert!(Cli::try_parse_from(["sietch", "--as", "liet", "keygen", "duncan"]).is_err());
    }

    #[test]
    fn import_needs_both_files() {
        let cli = Cli::try_parse_from([
            "sietch",
            "import",
            "duncan",
            "--self-file",
            "self.md",
            "--moments-file",
            "moments.md",
        ])
        .unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Import {
                agent: AgentId::Duncan,
                ..
            })
        ));
        assert!(
            Cli::try_parse_from(["sietch", "import", "duncan", "--self-file", "self.md"]).is_err()
        );
    }
}
