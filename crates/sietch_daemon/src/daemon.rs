//! The daemon: wires the storages, serves its transports, registers its services and supervises
//! them until it is told to stop.

use std::{future::Future, sync::Arc};

use sietch_agents::{Diary, FreeAgent, Sessions, Voice};
use sietch_approvals::{ApprovalError, Approvals, TerminalNotifier};
use sietch_auth::TokenAuth;
use sietch_common::SystemClock;
use sietch_context::Context;
use sietch_guardrails::{Base, Guardrails, GuardrailsError, Replica};
use sietch_history::{HistoryError, LocalHistory};
use sietch_identity::{Identity, LocalIdentityStore};
use sietch_model::AnthropicModel;
use sietch_observability::{LedgerError, LocalLedger, Observability};
use sietch_secrets::KeyFiles;
use sietch_state::{DuckDbDurable, DurableError, State};
use sietch_storage::{DuckDb, StorageBackend as _, StorageError};
use sietch_tools::{LocalMachine, Tools};
use sietch_transport::Http;
use sietch_voice::GeminiSpeech;

use crate::{
    ApprovalsService, ChatService, Config, DashboardService, Directories, GuardrailsService,
    GuardrailsServiceError, HealthService, Registry, RegistryError, Served, ServedError,
    SessionsService, SupervisionPolicy,
};

/// A sietch daemon, built from its configuration.
#[derive(Debug)]
pub struct Daemon {
    config: Config,
}

/// Why the daemon could not start.
#[derive(Debug, thiserror::Error)]
pub enum DaemonError {
    /// The data directory could not be created.
    #[error("could not create the data directory")]
    DataDir(#[source] std::io::Error),
    /// No agent can be served.
    #[error("could not decide which agents to serve")]
    Served(#[from] ServedError),
    /// The history log could not be opened.
    #[error("could not open the history")]
    History(#[from] HistoryError),
    /// The cost ledger could not be opened.
    #[error("could not open the ledger")]
    Ledger(#[from] LedgerError),
    /// The runtime state's storage could not be opened.
    #[error("could not open the runtime state's storage")]
    Storage(#[from] StorageError),
    /// The runtime state could not be loaded.
    #[error("could not load the runtime state")]
    State(#[from] DurableError),
    /// The guardrails could not be seeded or synced.
    #[error("could not load the guardrails")]
    GuardrailsState(#[from] GuardrailsServiceError),
    /// The approval queue could not be read.
    #[error("could not read the approval queue")]
    Approvals(#[from] ApprovalError),
    /// The guardrails base could not be read.
    #[error("could not read the guardrails base {path}")]
    GuardrailsFile {
        /// The file.
        path: std::path::PathBuf,
        /// The cause.
        #[source]
        source: std::io::Error,
    },
    /// The guardrails base is not valid.
    #[error("invalid guardrails base")]
    Guardrails(#[from] GuardrailsError),
    /// A service needs a transport the daemon does not serve.
    #[error("could not register a service")]
    Registry(#[from] RegistryError),
}

/// The identity storage under `directories`: encrypted files, opened with the agents' key files.
#[must_use]
pub fn local_identity(directories: &Directories) -> Identity {
    Identity::new(
        Arc::new(LocalIdentityStore::new(
            directories.data_dir.join("identity"),
        )),
        Arc::new(KeyFiles::new(&directories.keys_dir)),
    )
}

impl Daemon {
    /// The daemon that `config` describes.
    #[must_use]
    pub const fn new(config: Config) -> Self {
        Self { config }
    }

    /// Run the services until `shutdown` resolves, then stop them. A service that fails once
    /// running is reported in the health and does not stop the daemon.
    ///
    /// # Errors
    /// [`DaemonError`] when a storage cannot be opened, no agent can be served, or a service
    /// needs a transport the daemon does not serve.
    pub async fn run(self, shutdown: impl Future<Output = ()> + Send) -> Result<(), DaemonError> {
        let config = self.config;
        let data_dir = &config.directories.data_dir;
        tokio::fs::create_dir_all(data_dir)
            .await
            .map_err(DaemonError::DataDir)?;
        let backend = DuckDb::new(data_dir.join("state.duckdb"));
        let kept = DuckDbDurable::open(backend.connect().await?).await?;
        let state = State::start_kept(Arc::new(kept)).await?;
        let approvals = Approvals::new(
            state.clone(),
            Arc::new(TerminalNotifier::default()),
            Arc::new(SystemClock),
            config.approval_timeout,
        );
        let expired = approvals.expire_waiting_actions().await?;
        if expired > 0 {
            tracing::info!(
                expired,
                "expired the actions that waited for Pedro before the restart"
            );
        }
        let identity = local_identity(&config.directories);
        let served = Served::resolve(&identity, None).await?;
        let history = LocalHistory::open(data_dir.join("history.jsonl")).await?;
        let ledger = LocalLedger::open(data_dir.join("ledger.jsonl")).await?;
        let model = AnthropicModel::new(
            &config.anthropic_api_key,
            config.model.id.clone(),
            config.model.max_tokens.get(),
        );
        let base = guardrails(config.guardrails.as_deref()).await?;
        let replica = Replica::default();
        let guardrails = GuardrailsService::new(state.clone(), approvals.clone(), replica.clone());
        guardrails.seed(&base).await?;
        guardrails.sync().await?;
        let diary = Diary::new(identity.clone(), Arc::new(SystemClock));
        let mut agent = FreeAgent::new(
            Context::new(identity),
            Arc::new(model),
            Arc::new(history),
            Observability::new(config.prices, Arc::new(ledger)),
            Arc::new(SystemClock),
        )
        .with_tools(Tools::new(Arc::new(LocalMachine), replica.clone()))
        .with_diary(diary)
        .with_approvals(approvals.clone());
        if let Some(voice) = config.voice {
            tracing::info!(model = %voice.model, voice = %voice.voice, "the agents can speak");
            let speech = GeminiSpeech::new(voice.api_key, voice.model, voice.voice);
            let mut spoken = Voice::new(Arc::new(speech), replica);
            if let Some(style) = voice.style {
                spoken = spoken.with_style(style);
            }
            agent = agent.with_voice(spoken);
        }
        let sessions = Sessions::new(state.clone(), agent.clone(), Arc::new(SystemClock));

        let mut registry = Registry::new(SupervisionPolicy::default());
        let http = Http::new(config.listen, Arc::new(TokenAuth::new(config.api_token)));
        registry.serve(
            DashboardService::PUBLIC_PATHS
                .into_iter()
                .fold(http, Http::public),
        );
        registry.register(HealthService::new(registry.health()))?;
        registry.register(guardrails)?;
        registry
            .register(ChatService::new(agent, served.clone()).with_sessions(sessions.clone()))?;
        registry.register(SessionsService::new(sessions, served))?;
        registry.register(ApprovalsService::new(approvals))?;
        registry.register(DashboardService::new(state.clone()))?;
        tracing::info!(listen = %config.listen, model = %config.model.id, "sietch daemon running");
        registry.run(shutdown).await;
        tracing::info!("sietch daemon stopped");
        Ok(())
    }
}

/// The guardrails base in the file at `path`, which seeds the guardrails on the first run;
/// without one, an empty base, which leaves every action to Pedro.
async fn guardrails(path: Option<&std::path::Path>) -> Result<Base, DaemonError> {
    let Some(path) = path else {
        tracing::warn!("no guardrails base configured: every tool call is left to Pedro");
        return Ok(Base::default());
    };
    let base =
        tokio::fs::read_to_string(path)
            .await
            .map_err(|source| DaemonError::GuardrailsFile {
                path: path.to_owned(),
                source,
            })?;
    Ok(Guardrails::from_json(&base)?.base().clone())
}
