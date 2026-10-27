//! Approvals: what only Pedro can decide waits in a queue kept in the runtime state, so it
//! survives a restart or a failover. Pedro is alerted through a [`Notifier`] and answers from any
//! client; whoever asked waits for the answer, while the rest of the agent's work goes on.

mod notifier;
mod queue;

pub use notifier::{InMemoryNotifier, Notifier, NotifyError, TerminalNotifier};
pub use queue::{Answer, Approval, ApprovalError, ApprovalId, Approvals, Kind, Status};
