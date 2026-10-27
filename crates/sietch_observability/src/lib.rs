//! Observability: every model call becomes a [`CallRecord`] (tokens, cache reads and writes,
//! cost, summarized reasoning) appended to a [`Ledger`].

mod ledger;
mod observability;
mod pricing;

pub use ledger::{InMemoryLedger, Ledger, LedgerError, LocalLedger};
pub use observability::{CallRecord, Observability, ObservabilityError};
pub use pricing::{Cost, ModelPrice, PriceError, PriceTable, UsdPerMillionTokens};
