//! What the GUI asks of a sietch daemon, and a mock that answers it.
//!
//! [`Client`] is the whole surface: the screens depend on it, never on a transport. The real
//! daemon is reached through an HTTP implementation (not written yet); until then [`MockClient`]
//! stands in, and what it does becomes the contract Pedro implements in the daemon. Each wire
//! type says in its doc whether the daemon already serves it (`existing`) or it is `proposed`.
//!
//! Nothing here imports `gpui`, and nothing assumes a runtime: futures and streams are plain
//! `futures` types.

use std::fmt;

use futures::{future::BoxFuture, stream::BoxStream};
use sietch_common::SessionId;

mod approval;
mod guardrails;
mod health;
mod mock;
mod replay;
mod session;
mod turn;

pub use approval::{
    Answer, Answered, Approval, ApprovalId, ApprovalKind, ApprovalStatus, ApprovalView,
};
pub use guardrails::{ActionKind, AgentRule, Effect, GuardrailsView, ProjectRule, Rule};
pub use health::{Health, ServiceHealth, Status};
pub use mock::{Ask, MockClient, Step};
pub use replay::Replay;
pub use session::{EndedSession, OpenSession, Opener, SessionView, Stage};
pub use sietch_common::ToolCall;
pub use turn::{Outcome, TurnEvent};

/// The events of one turn, as they happen. A failure to start, or one midway, arrives in-band as
/// the stream's last item.
pub type TurnStream = BoxStream<'static, Result<TurnEvent, ClientError>>;

/// A sietch daemon, as the GUI sees it.
pub trait Client: Send + Sync + fmt::Debug {
    /// The daemon's health, per service. A daemon that is `down` still answers with its body.
    ///
    /// # Errors
    /// [`ClientError::Unauthenticated`] or [`ClientError::Unavailable`].
    fn health(&self) -> BoxFuture<'_, Result<Health, ClientError>>;

    /// The open sessions, oldest first.
    ///
    /// # Errors
    /// [`ClientError::Unauthenticated`] or [`ClientError::Unavailable`].
    fn sessions(&self) -> BoxFuture<'_, Result<Vec<SessionView>, ClientError>>;

    /// Open a session; its id comes back once it exists.
    ///
    /// # Errors
    /// [`ClientError::Invalid`] for a blank objective or a project that is not absolute and
    /// normalized; [`ClientError::NotFound`] when this daemon does not serve the agent.
    fn open_session(&self, request: OpenSession) -> BoxFuture<'_, Result<SessionId, ClientError>>;

    /// Send `text` to `session` and stream what follows. The turn runs to its end even if the
    /// stream is dropped.
    ///
    /// The stream's single failure is its last item: [`ClientError::NotFound`] for an unknown
    /// session, [`ClientError::Conflict`] while another turn of that session runs,
    /// [`ClientError::Invalid`] for blank text.
    fn turn(&self, session: SessionId, text: String) -> TurnStream;

    /// What happened in `session` so far, oldest first: what Pedro said and the events of each
    /// turn, with their moments (`proposed`: `GET /sessions/{id}/events`).
    ///
    /// # Errors
    /// [`ClientError::NotFound`] for an unknown session; [`ClientError::Unauthenticated`] or
    /// [`ClientError::Unavailable`].
    fn replay(&self, session: SessionId) -> BoxFuture<'_, Result<Vec<Replay>, ClientError>>;

    /// Close `session`, whose end the agent proposed.
    ///
    /// # Errors
    /// [`ClientError::NotFound`]; [`ClientError::Conflict`] when no end is proposed or a turn
    /// runs; [`ClientError::Forbidden`] when the free agent opened it.
    fn end_session(&self, session: SessionId) -> BoxFuture<'_, Result<EndedSession, ClientError>>;

    /// The approval queue, oldest first. The daemon lists only the pending ones today; the mock
    /// (`proposed`) lists the answered and expired ones too, told apart by their status.
    ///
    /// # Errors
    /// [`ClientError::Unauthenticated`] or [`ClientError::Unavailable`].
    fn approvals(&self) -> BoxFuture<'_, Result<Vec<ApprovalView>, ClientError>>;

    /// Answer an approval. A turn that waits on it goes on. A persistent answer, an approval or a
    /// refusal, also adds a rule to the guardrails (`allow` or `deny`), which comes back in
    /// [`Answered`].
    ///
    /// # Errors
    /// [`ClientError::NotFound`]; [`ClientError::Conflict`] when it was already answered;
    /// [`ClientError::Gone`] when it expired; [`ClientError::Invalid`] when the approval
    /// is persistent but has no agent or no action to turn into a rule.
    fn answer(
        &self,
        approval: ApprovalId,
        answer: Answer,
    ) -> BoxFuture<'_, Result<Answered, ClientError>>;

    /// The rules in force: the base ones, and each project's. A rule a persistent approval added
    /// is among the base ones and names the agent it is tied to.
    ///
    /// # Errors
    /// [`ClientError::Unauthenticated`] or [`ClientError::Unavailable`].
    fn guardrails(&self) -> BoxFuture<'_, Result<GuardrailsView, ClientError>>;
}

/// Why a request to the daemon did not succeed. The variants are the ones a screen reacts to
/// differently; the HTTP code each stands for is in its doc.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClientError {
    /// The token was refused (401). The user must sign in again.
    #[error("the daemon refused the credential")]
    Unauthenticated,
    /// The caller may not do this (403).
    #[error("not allowed: {reason}")]
    Forbidden {
        /// What the daemon said.
        reason: String,
    },
    /// What was asked for does not exist, or this daemon does not serve it (404).
    #[error("not found: {what}")]
    NotFound {
        /// What was not found.
        what: String,
    },
    /// The request clashes with the current state: a turn already runs, an approval was already
    /// answered (409).
    #[error("conflict: {reason}")]
    Conflict {
        /// What the daemon said.
        reason: String,
    },
    /// What was asked for expired (410).
    #[error("gone: {what}")]
    Gone {
        /// What expired.
        what: String,
    },
    /// The request itself is wrong (400).
    #[error("invalid request: {reason}")]
    Invalid {
        /// What is wrong with it.
        reason: String,
    },
    /// The daemon could not be reached, or is not serving (no answer, 502, 503).
    #[error("the daemon is unavailable: {reason}")]
    Unavailable {
        /// What went wrong.
        reason: String,
    },
    /// The daemon answered something this client does not understand.
    #[error("the daemon sent something unexpected: {reason}")]
    Protocol {
        /// What was unexpected.
        reason: String,
    },
}
