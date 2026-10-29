//! Typed error hierarchies for `sietch_leased_reactive`.

use thiserror::Error;

/// Root error enum for reactive LeaseD.
#[derive(Debug, Error)]
pub enum ReactiveError {
    /// Invalid node identifier.
    #[error("invalid node identifier: {0}")]
    InvalidNodeId(String),

    /// Invalid configuration parameter.
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),

    /// Error during stream polling or multiplexing.
    #[error("stream error: {0}")]
    Stream(#[from] StreamError),

    /// Invariant failure during pure state reduction.
    #[error("reducer invariant error: {0}")]
    Reducer(#[from] ReducerError),

    /// Outbound action execution failure.
    #[error("sink dispatch error: {0}")]
    Sink(#[from] SinkError),
}

/// Errors originating from event streams.
#[derive(Debug, Error)]
pub enum StreamError {
    /// OS kernel filter error.
    #[error("kernel process stream error: {0}")]
    KernelFilter(String),

    /// IPC framing or disconnect.
    #[error("IPC heartbeat stream error: {0}")]
    Ipc(String),

    /// NATS JetStream connectivity failure.
    #[error("cluster stream connection failed: {0}")]
    Cluster(String),
}

/// Errors originating from the pure state reducer.
#[derive(Debug, Error)]
pub enum ReducerError {
    /// Mandate monotonicity violated.
    #[error("non-monotonic mandate transition: current {current}, proposed {proposed}")]
    NonMonotonicMandate {
        /// Current recognized mandate.
        current: u64,
        /// Proposed lower mandate.
        proposed: u64,
    },

    /// Out-of-order sequence detected.
    #[error("out-of-order sequence: expected >= {expected}, got {actual}")]
    OutOfOrderSequence {
        /// Expected minimum sequence.
        expected: u64,
        /// Actual sequence.
        actual: u64,
    },
}

/// Errors originating from action execution sinks.
#[derive(Debug, Error)]
pub enum SinkError {
    /// NATS JetStream publish error.
    #[error("NATS action dispatch failed: {0}")]
    NatsPublish(String),

    /// IPC socket write error.
    #[error("IPC socket dispatch failed: {0}")]
    IpcWrite(String),

    /// Observability ledger append error.
    #[error("audit ledger write failed: {0}")]
    AuditLedger(String),
}
