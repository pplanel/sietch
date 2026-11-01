//! The Guardrails service: the single guardrails, kept in the runtime state, synced into the
//! replica each daemon decides from (ADR 0004).
//!
//! Over HTTP, `GET /guardrails` shows the base and the project rules; `PUT /guardrails` with
//! `{"rules": [...]}` replaces the base, taking effect without a restart; `POST
//! /guardrails/projects` with `{"project": "/abs/root", "rule": {...}}` proposes a project rule,
//! which enters Pedro's queue and applies only once he approves it.

use axum::{
    Json, Router,
    extract::State as Shared,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::json;
use sietch_approvals::{ApprovalError, ApprovalId, Approvals, Kind, Status};
use sietch_common::error_chain;
use sietch_guardrails::{Base, Guardrails, ProjectRule, Replica};
use sietch_state::{Expected, Key, KeyError, State, StateError};
use sietch_transport::HttpRoutes;
use tokio_util::sync::CancellationToken;

use crate::{Health, HttpService, Service, ServiceContext, ServiceError, ServiceSpec};

const BASE: &str = "guardrails/base";
const PROJECTS: &str = "guardrails/projects";
const PROPOSALS: &str = "guardrails/proposals";

/// Keeps the single guardrails and this daemon's replica of them.
#[derive(Debug, Clone)]
pub struct GuardrailsService {
    state: State,
    approvals: Approvals,
    replica: Replica,
}

/// Why the guardrails could not be read, written or synced.
#[derive(Debug, thiserror::Error)]
pub enum GuardrailsServiceError {
    /// The runtime state failed.
    #[error("the runtime state failed")]
    State(#[from] StateError),
    /// A guardrails key could not be built.
    #[error("invalid guardrails key")]
    Key(#[from] KeyError),
    /// The approval queue failed.
    #[error("the approval queue failed")]
    Approvals(#[from] ApprovalError),
    /// A rule of the base to seed cannot hold as written.
    #[error("the guardrails base cannot be seeded: {0}")]
    InvalidBase(String),
}

impl GuardrailsService {
    /// The service keeping the guardrails in `state`, asking Pedro through `approvals`, and
    /// syncing them into `replica`.
    #[must_use]
    pub const fn new(state: State, approvals: Approvals, replica: Replica) -> Self {
        Self {
            state,
            approvals,
            replica,
        }
    }

    /// Put `base` in the state unless it holds one already: the first run seeds it, later runs
    /// keep what Pedro changed since.
    ///
    /// # Errors
    /// [`GuardrailsServiceError::InvalidBase`] when one of its rules cannot hold as written;
    /// [`GuardrailsServiceError`] when the state fails.
    pub async fn seed(&self, base: &Base) -> Result<(), GuardrailsServiceError> {
        if let Some(problem) = base.rules.iter().find_map(sietch_guardrails::Rule::problem) {
            return Err(GuardrailsServiceError::InvalidBase(problem));
        }
        match self
            .state
            .put(&Key::parse(BASE)?, base, Expected::Absent)
            .await
        {
            Ok(_) | Err(StateError::Conflict { .. }) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    /// Bring the replica up to the state, and settle the proposals Pedro answered: an approved
    /// one becomes a project rule, any other answer drops it.
    ///
    /// # Errors
    /// [`GuardrailsServiceError`] when the state or the queue fails.
    pub async fn sync(&self) -> Result<(), GuardrailsServiceError> {
        let snapshot = self.state.snapshot();
        let proposals = Key::parse(PROPOSALS)?;
        for key in snapshot.keys_under(&proposals) {
            let Some((rule, version)) = snapshot.get::<ProjectRule>(key)? else {
                continue;
            };
            let id = key.as_str().rsplit('/').next().unwrap_or_default();
            let status = ApprovalId::parse(id).and_then(|id| self.approvals.status(id));
            match status {
                Ok(Status::Pending) => continue,
                Ok(Status::Approved) => {
                    let rule_key = Key::parse(&format!("{PROJECTS}/{id}"))?;
                    self.state.put(&rule_key, &rule, Expected::Any).await?;
                }
                Ok(Status::Refused { .. } | Status::Expired) | Err(ApprovalError::NotFound(_)) => {}
                Err(error) => return Err(error.into()),
            }
            match self.state.delete(key, Expected::At(version)).await {
                Ok(_) | Err(StateError::Conflict { .. }) => {}
                Err(error) => return Err(error.into()),
            }
        }
        self.replica.replace(self.read()?);
        Ok(())
    }

    /// The guardrails as the state holds them now.
    fn read(&self) -> Result<Guardrails, GuardrailsServiceError> {
        let snapshot = self.state.snapshot();
        let base = snapshot
            .get::<Base>(&Key::parse(BASE)?)?
            .map_or_else(Base::default, |(base, _)| base);
        let projects = snapshot
            .keys_under(&Key::parse(PROJECTS)?)
            .map(|key| snapshot.get::<ProjectRule>(key))
            .filter_map(Result::transpose)
            .map(|found| found.map(|(rule, _)| rule))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Guardrails::new(base.rules).with_projects(projects))
    }

    async fn propose(&self, proposal: ProjectRule) -> Result<ApprovalId, GuardrailsServiceError> {
        let what = format!(
            "project rule for {}: {}",
            proposal.project.display(),
            serde_json::to_string(&proposal.rule)
                .unwrap_or_else(|error| format!("(a rule that cannot be shown: {error})"))
        );
        let id = self
            .approvals
            .submit(
                Kind::ProjectRule,
                None,
                what,
                "every project rule needs Pedro's approval".into(),
            )
            .await?;
        let kept = match Key::parse(&format!("{PROPOSALS}/{id}")) {
            Ok(key) => self
                .state
                .put(&key, &proposal, Expected::Absent)
                .await
                .map(drop)
                .map_err(GuardrailsServiceError::from),
            Err(error) => Err(error.into()),
        };
        if let Err(error) = kept {
            // Without the proposal, a yes would apply nothing: close the approval now.
            if let Err(closing) = self
                .approvals
                .answer(id, false, Some("the proposal could not be kept".into()))
                .await
            {
                tracing::error!(%id, error = %error_chain(&closing), "could not close an approval whose proposal was lost");
            }
            return Err(error);
        }
        Ok(id)
    }
}

impl HttpService for GuardrailsService {
    fn routes(&self) -> HttpRoutes {
        HttpRoutes::protected(
            Router::new()
                .route("/guardrails", get(show).put(replace))
                .route("/guardrails/projects", post(propose))
                .with_state(self.clone()),
        )
    }
}

impl Service for GuardrailsService {
    type Spec = ServiceSpec;

    fn name(&self) -> &'static str {
        "guardrails"
    }

    async fn run(
        &self,
        cx: ServiceContext<ServiceSpec>,
        cancel: CancellationToken,
    ) -> Result<(), ServiceError> {
        let reporter = cx.reporter;
        self.sync().await.map_err(ServiceError::new)?;
        reporter.ready();
        let mut changes = self.state.clone();
        let mut beats = tokio::time::interval(reporter.heartbeat());
        let mut health = Health::up();
        loop {
            tokio::select! {
                () = cancel.cancelled() => return Ok(()),
                seen = changes.changed() => {
                    seen.map_err(ServiceError::new)?;
                    health = match self.sync().await {
                        Ok(()) => Health::up(),
                        Err(error) => {
                            tracing::warn!(error = %error_chain(&error), "could not sync the guardrails; deciding from the replica");
                            Health::degraded("the replica could not be synced")
                        }
                    };
                    reporter.health(health.clone());
                }
                _ = beats.tick() => reporter.health(health.clone()),
            }
        }
    }
}

async fn show(Shared(service): Shared<GuardrailsService>) -> Response {
    let guardrails = service.replica.current();
    Json(json!({"rules": guardrails.base().rules, "projects": guardrails.projects()}))
        .into_response()
}

async fn replace(Shared(service): Shared<GuardrailsService>, Json(base): Json<Base>) -> Response {
    if let Some(problem) = base.rules.iter().find_map(sietch_guardrails::Rule::problem) {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": problem}))).into_response();
    }
    let written = match Key::parse(BASE) {
        Ok(key) => service
            .state
            .put(&key, &base, Expected::Any)
            .await
            .map_err(GuardrailsServiceError::from),
        Err(error) => Err(error.into()),
    };
    if let Err(error) = written {
        return failure(&error);
    }
    match service.sync().await {
        Ok(()) => Json(json!({"rules": base.rules.len()})).into_response(),
        // The base is kept; the replica catches up on the next sync.
        Err(error) => {
            tracing::warn!(error = %error_chain(&error), "kept the base, but could not sync the replica");
            (
                StatusCode::ACCEPTED,
                Json(json!({"rules": base.rules.len(), "synced": false})),
            )
                .into_response()
        }
    }
}

async fn propose(
    Shared(service): Shared<GuardrailsService>,
    Json(proposal): Json<ProjectRule>,
) -> Response {
    if let Some(problem) = proposal.problem() {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": problem}))).into_response();
    }
    match service.propose(proposal).await {
        Ok(id) => (StatusCode::ACCEPTED, Json(json!({"approval": id}))).into_response(),
        Err(error) => failure(&error),
    }
}

fn failure(error: &GuardrailsServiceError) -> Response {
    tracing::error!(error = %error_chain(error), "the guardrails failed");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({"error": error.to_string()})),
    )
        .into_response()
}
