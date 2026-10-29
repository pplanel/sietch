//! Typestate markers and capability tokens.
//!
//! Each type in this module represents a distinct operational phase of `LeaseD`.
//! In accordance with Rust's affine type system, transitions consume the previous
//! state by value, preventing stale leadership usage or split-brain operations.

use std::marker::PhantomData;
use sietch_common::Timestamp;
use crate::types::{FencingToken, Mandate, Role};

/// Sealed trait marking valid operational states for [`crate::protocol::LeaseD`].
pub trait LeaseState: private::Sealed {
    /// Returns the active role corresponding to this state.
    fn role(&self) -> Role;

    /// Human-readable label for the state.
    fn state_name(&self) -> &'static str;
}

mod private {
    pub trait Sealed {}
}

/// Standby state where the local daemon operates as a follower.
///
/// In this state, `LeaseD` continuously watches the cluster lease held by
/// another node and monitors local daemon heartbeats. No fencing tokens can
/// be minted in this state.
#[derive(Debug, Clone)]
pub struct Follower {
    /// Identifier of the currently recognized remote principal (if known).
    pub current_leader: Option<crate::types::NodeId>,
    /// Last observed cluster mandate.
    pub observed_mandate: Mandate,
}

impl private::Sealed for Follower {}
impl LeaseState for Follower {
    fn role(&self) -> Role {
        Role::Follower
    }
    fn state_name(&self) -> &'static str {
        "Follower"
    }
}

/// Transient state while a lease acquisition or election claim is in-flight with NATS JetStream.
///
/// Prevents concurrent re-entrant election claims and ensures timeout tracking.
#[derive(Debug)]
pub struct Candidate {
    /// Timestamp when the election claim was initiated.
    pub election_started_at: Timestamp,
    /// Mandate proposed for the claim.
    pub proposed_mandate: Mandate,
}

impl private::Sealed for Candidate {}
impl LeaseState for Candidate {
    fn role(&self) -> Role {
        Role::Follower
    }
    fn state_name(&self) -> &'static str {
        "Candidate"
    }
}

/// Active leadership state.
///
/// In this state, the local node has acquired the cluster lease in NATS JetStream.
/// It exclusively possesses the capability to mint [`MandateGuard`]s and issue
/// atomic fenced writes.
#[derive(Debug)]
pub struct Principal {
    /// The granted mandate for this leadership term.
    pub mandate: Mandate,
    /// Sequence number of the lease message in JetStream Raft log.
    pub lease_epoch: u64,
    /// Absolute timestamp when the current lease will expire unless renewed.
    pub expires_at: Timestamp,
    /// Number of successful renewals during this term.
    pub renewals_count: u64,
}

impl private::Sealed for Principal {}
impl LeaseState for Principal {
    fn role(&self) -> Role {
        Role::Principal
    }
    fn state_name(&self) -> &'static str {
        "Principal"
    }
}

/// Quarantine or terminal state after stepping down, losing a renewal, or detecting daemon crash.
///
/// A node in this state must complete cleanup and release NATS resources before
/// returning to the [`Follower`] state.
#[derive(Debug)]
pub struct SteppedDown {
    /// Specific reason that triggered demotion.
    pub reason: StepDownReason,
    /// Timestamp when demotion occurred.
    pub demoted_at: Timestamp,
}

impl private::Sealed for SteppedDown {}
impl LeaseState for SteppedDown {
    fn role(&self) -> Role {
        Role::Follower
    }
    fn state_name(&self) -> &'static str {
        "SteppedDown"
    }
}

/// Root cause that necessitated stepping down from leadership.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepDownReason {
    /// Local daemon process terminated or was killed (SIGKILL, panic).
    DaemonProcessDied { exit_code: Option<i32>, signal: Option<i32> },
    /// Local daemon hung or missed heartbeats exceeding the grace period.
    HeartbeatTimeout { elapsed_since_last: std::time::Duration },
    /// NATS JetStream lease renewal was refused due to fencing or Raft election.
    RenewalRefused { reason: String },
    /// Network partition detected; cluster quorum lost.
    QuorumLost,
    /// Explicit graceful shutdown requested by operator or launchd.
    GracefulDemotion,
}

/// Capability token proving active leadership.
///
/// Passed to storage operations to enforce atomic fencing.
#[derive(Debug)]
pub struct MandateGuard<'a> {
    pub(crate) token: FencingToken,
    pub(crate) _marker: PhantomData<&'a Principal>,
}

impl<'a> MandateGuard<'a> {
    /// Returns the active fencing token.
    #[must_use]
    pub const fn fencing_token(&self) -> &FencingToken {
        &self.token
    }

    /// Returns the active mandate.
    #[must_use]
    pub const fn mandate(&self) -> Mandate {
        self.token.mandate
    }
}
