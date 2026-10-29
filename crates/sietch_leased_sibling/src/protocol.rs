//! What the daemon and `LeaseD` say to each other on the well-known socket.

use std::future::Future;

use crate::{arbiter::Mandate, watch::ProcessIdentity};

/// The function a daemon serves at a given moment (GLOSSARY: role).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Holds the lease.
    Principal,
    /// Does not.
    Follower,
}

/// The role and, for a principal, the mandate every write must carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoleView {
    /// The role.
    pub role: Role,
    /// Present exactly when `role` is [`Role::Principal`].
    pub mandate: Option<Mandate>,
}

/// The first message of a daemon: "this is who I am".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hello {
    /// The daemon's process; `LeaseD` arms its watch on exactly this.
    pub process: ProcessIdentity,
}

/// What a daemon may ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Introduce yourself; must be the first request on a connection.
    Hello(Hello),
    /// "I am alive." Renewal depends on these.
    Heartbeat,
    /// "Tell me the role now and whenever it changes."
    WatchRole,
}

/// What `LeaseD` answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// Accepted.
    Ok,
    /// The current role; sent once for [`Request::WatchRole`] and again on each change.
    Role(RoleView),
    /// Refused: the peer failed the [`SocketGuard`] check or did not say hello first.
    Refused,
}

/// Decides whether a connecting peer may talk to `LeaseD` at all.
///
/// The real adapter checks the peer's uid and pid (`LOCAL_PEERCRED`, `LOCAL_PEERPID`) against
/// the [`Hello`]. Without this, any local process could claim to be the daemon.
pub trait SocketGuard: Send + Sync {
    /// Accept or refuse `hello` from the connection it arrived on.
    ///
    /// # Errors
    /// [`SocketError::PeerMismatch`] when the credentials do not match `hello`.
    fn admit(&self, hello: &Hello) -> Result<(), SocketError>;

    /// Read the next request from the connection.
    ///
    /// # Errors
    /// [`SocketError::Closed`] when the peer hung up (also a death signal).
    fn next_request(&mut self) -> impl Future<Output = Result<Request, SocketError>> + Send;

    /// Send a reply.
    ///
    /// # Errors
    /// [`SocketError::Closed`] when the peer hung up.
    fn reply(&mut self, reply: Reply) -> impl Future<Output = Result<(), SocketError>> + Send;
}

/// Why a socket operation failed.
#[derive(Debug, thiserror::Error)]
pub enum SocketError {
    /// The peer closed the socket.
    #[error("the peer closed the socket")]
    Closed,
    /// The peer's credentials do not match what it claimed.
    #[error("the peer is not who it says it is")]
    PeerMismatch,
    /// Reading or writing failed.
    #[error("socket i/o failed")]
    Io(#[source] std::io::Error),
}
