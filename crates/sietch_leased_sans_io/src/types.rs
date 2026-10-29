//! The vocabulary shared by the machine and its driver.

/// The number of the period during which a daemon is principal (GLOSSARY: mandate).
///
/// Strictly increasing. A write with a smaller mandate than the current one is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mandate(u64);

impl Mandate {
    /// The mandate after this one.
    #[must_use]
    pub const fn next(self) -> Self {
        todo!()
    }
}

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

/// The precondition a state write carries so the arbiter can refuse it atomically when the
/// lease it was made under is no longer current (ADR 0009: expected-last-sequence).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fence {
    /// The mandate the writer believes it holds.
    pub mandate: Mandate,
    /// The stream sequence the write expects to be last.
    pub expected_last_sequence: u64,
}

/// Ties an async result back to the [`crate::Command`] that asked for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CorrelationId(u64);

/// How the daemon's death was learned. The machine releases the lease early only for the
/// confirmed kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeathKind {
    /// The process exit was observed (`waitpid` or kqueue): **confirmed**.
    Exited,
    /// The IPC socket closed: **confirmed** only if the driver can tie it to the process.
    SocketClosed,
    /// No heartbeat in time: dead or hung, **not confirmed**; the lease is left to lapse.
    Silent,
}

impl DeathKind {
    /// Whether the death is known, so the lease may be released early.
    #[must_use]
    pub const fn is_confirmed(self) -> bool {
        todo!()
    }
}
