//! `sietch`: starts the daemon and serves the HTTP API until interrupted.

use std::sync::Arc;

use anyhow::Context as _;
use sietch::{Config, log_filter, router};
use sietch_agents::FreeAgent;
use sietch_auth::TokenAuth;
use sietch_common::SystemClock;
use sietch_history::LocalHistory;
use sietch_model::AnthropicModel;
use sietch_observability::{LocalLedger, Observability};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(log_filter().context("could not configure logging")?)
        .init();
    let config = Config::from_env().context("could not configure the daemon")?;

    tokio::fs::create_dir_all(&config.data_dir)
        .await
        .with_context(|| format!("could not create {}", config.data_dir.display()))?;
    let history = LocalHistory::open(config.data_dir.join("history.jsonl")).await?;
    let ledger = LocalLedger::open(config.data_dir.join("ledger.jsonl")).await?;
    let model = AnthropicModel::new(
        &config.anthropic_api_key,
        config.model.id.clone(),
        config.model.max_tokens.get(),
    );
    let agent = FreeAgent::new(
        Arc::new(model),
        Arc::new(history),
        Observability::new(config.prices, Arc::new(ledger)),
        Arc::new(SystemClock),
    );
    let app = router(Arc::new(TokenAuth::new(config.api_token)), agent);

    let listener = tokio::net::TcpListener::bind(config.listen)
        .await
        .with_context(|| format!("could not listen on {}", config.listen))?;
    tracing::info!(listen = %config.listen, model = %config.model.id, "sietch daemon serving");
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
