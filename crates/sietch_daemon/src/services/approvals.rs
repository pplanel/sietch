//! The Approvals service: Pedro lists what waits for him and answers it, from any client.
//!
//! Over HTTP, `GET /approvals` lists the pending approvals, oldest first, and
//! `POST /approvals/{id}` with `{"approve": true}` or `{"approve": false, "reason": "..."}`
//! answers one: 404 when there is no such approval, 409 when it was answered already, 410 when
//! nothing waits for it any more.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::json;
use sietch_approvals::{ApprovalError, ApprovalId, Approvals};
use sietch_common::error_chain;
use sietch_transport::HttpRoutes;

use crate::{HttpService, Service, ServiceSpec};

/// Serves the approval queue to Pedro.
#[derive(Debug, Clone)]
pub struct ApprovalsService {
    approvals: Approvals,
}

impl ApprovalsService {
    /// The service over `approvals`.
    #[must_use]
    pub const fn new(approvals: Approvals) -> Self {
        Self { approvals }
    }
}

impl Service for ApprovalsService {
    type Spec = ServiceSpec;

    fn name(&self) -> &'static str {
        "approvals"
    }
}

impl HttpService for ApprovalsService {
    fn routes(&self) -> HttpRoutes {
        HttpRoutes::protected(
            Router::new()
                .route("/approvals", get(list))
                .route("/approvals/{id}", post(answer))
                .with_state(self.approvals.clone()),
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnswerBody {
    approve: bool,
    reason: Option<String>,
}

async fn list(State(approvals): State<Approvals>) -> Response {
    match approvals.pending() {
        Ok(pending) => Json(pending).into_response(),
        Err(error) => failure(&error),
    }
}

async fn answer(
    State(approvals): State<Approvals>,
    Path(id): Path<String>,
    Json(body): Json<AnswerBody>,
) -> Response {
    let answered = match ApprovalId::parse(&id) {
        Ok(id) => approvals.answer(id, body.approve, body.reason).await,
        Err(error) => Err(error),
    };
    match answered {
        Ok(()) => Json(json!({"answered": id})).into_response(),
        Err(error) => failure(&error),
    }
}

fn failure(error: &ApprovalError) -> Response {
    let status = match error {
        ApprovalError::NotFound(_) => StatusCode::NOT_FOUND,
        ApprovalError::AlreadyAnswered(_) => StatusCode::CONFLICT,
        ApprovalError::Expired(_) => StatusCode::GONE,
        ApprovalError::State(_) | ApprovalError::Key(_) => {
            tracing::error!(error = %error_chain(error), "the approval queue failed");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    };
    (status, Json(json!({"error": error.to_string()}))).into_response()
}
