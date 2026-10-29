//! Unix domain socket IPC protocol between `LeaseD` and the local daemon.

use std::time::Duration;
use crate::error::IpcError;
use crate::types::{DaemonHeartbeat, Mandate, Role};

/// Inbound command or heartbeat from local daemon to `LeaseD`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboundDaemonMessage {
    /// Periodic heartbeat keeping the lease alive.
    Heartbeat(DaemonHeartbeat),
    /// Query asking for current role and mandate.
    QueryRole,
    /// Notification that daemon is performing a graceful shutdown and relinquishing leadership.
    GracefulRelinquish,
}

/// Outbound message from `LeaseD` to the local daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutboundDaemonNotification {
    /// Role update informing daemon whether it must assume Principal or Follower responsibilities.
    RoleChanged {
        /// Assigned cluster role.
        role: Role,
        /// Current valid mandate (valid only when role is [`Role::Principal`]).
        mandate: Option<Mandate>,
    },
    /// Acknowledgment of heartbeat receipt with next expected deadline.
    HeartbeatAck {
        /// Sequence number of acknowledged heartbeat.
        sequence: u64,
        /// Maximum duration before next heartbeat must be received.
        deadline: Duration,
    },
    /// Emergency step-down command ordering daemon to halt writes immediately.
    HaltWrites {
        /// Reason for emergency halt.
        reason: String,
    },
}

/// Abstract IPC server communicating with the local daemon over a Unix domain socket.
pub trait DaemonIpcServer: std::fmt::Debug + Send + Sync {
    /// Receives the next message from the daemon, with an optional timeout.
    ///
    /// # Errors
    /// Returns [`IpcError`] if the connection breaks or times out.
    fn receive_message(
        &mut self,
        timeout: Option<Duration>,
    ) -> Result<InboundDaemonMessage, IpcError>;

    /// Sends a notification or mandate update to the daemon.
    ///
    /// # Errors
    /// Returns [`IpcError`] on socket write failure.
    fn send_notification(&mut self, notification: OutboundDaemonNotification) -> Result<(), IpcError>;
}
