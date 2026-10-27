//! `sietch`: runs the daemon until interrupted, or manages the identity of the agents.

use std::{io::Write as _, path::PathBuf};

use anyhow::Context as _;
use clap::{Parser, Subcommand};
use sietch_common::AgentId;
use sietch_daemon::{Config, Daemon, Directories, local_identity, start_logging};
use sietch_identity::{Import, Version};
use sietch_secrets::KeyFiles;

/// The sietch daemon: the body where Liet, Duncan and Thufir live.
#[derive(Debug, Parser)]
#[command(version)]
struct Cli {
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
    /// List the versions of an agent's self, oldest first. None is ever deleted.
    SelfVersions { agent: AgentId },
    /// Bring an agent's self back to an earlier version. That text becomes the next version, so
    /// nothing in between is lost.
    SelfRollback {
        agent: AgentId,
        /// The version to bring back, as `self-versions` lists it.
        version: u64,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    start_logging().context("could not start the logging")?;
    match cli.command {
        Some(Command::Keygen { agent }) => keygen(agent).await,
        Some(Command::Import {
            agent,
            self_file,
            moments_file,
        }) => import(agent, self_file, moments_file).await,
        Some(Command::SelfVersions { agent }) => self_versions(agent).await,
        Some(Command::SelfRollback { agent, version }) => self_rollback(agent, version).await,
        None => serve().await,
    }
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

async fn self_versions(agent: AgentId) -> anyhow::Result<()> {
    let directories = Directories::from_env()
        .await
        .context("could not configure the daemon")?;
    let versions = local_identity(&directories)
        .core_versions(agent)
        .await
        .with_context(|| format!("could not read the versions of {agent}'s self"))?;
    let listed: Vec<String> = versions.iter().map(ToString::to_string).collect();
    writeln!(std::io::stdout(), "{}", listed.join(" ")).context("could not print the versions")?;
    Ok(())
}

async fn self_rollback(agent: AgentId, version: u64) -> anyhow::Result<()> {
    let directories = Directories::from_env()
        .await
        .context("could not configure the daemon")?;
    let applied = local_identity(&directories)
        .roll_back_core(agent, Version(version))
        .await
        .with_context(|| format!("could not roll {agent}'s self back to v{version}"))?;
    writeln!(
        std::io::stdout(),
        "{agent}'s self is back to v{version}, now {applied}"
    )
    .context("could not print the result")?;
    Ok(())
}

async fn serve() -> anyhow::Result<()> {
    let config = Config::from_env()
        .await
        .context("could not configure the daemon")?;
    Daemon::new(config)
        .run(shutdown())
        .await
        .context("could not run the daemon")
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
    fn started_with_nothing_it_runs_the_daemon() {
        let cli = Cli::try_parse_from(["sietch"]).unwrap();
        assert!(cli.command.is_none());
    }

    #[test]
    fn a_name_that_is_not_an_agent_is_refused() {
        assert!(Cli::try_parse_from(["sietch", "keygen", "paul"]).is_err());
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
