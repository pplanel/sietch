//! History: the record of what each query asked and how it was answered, written through
//! [`HistoryWriter`]. The daemon's default destination is the [`LocalHistory`] log.

mod entry;
mod writer;

pub use entry::{HistoryEntry, HistoryEvent};
pub use writer::{HistoryError, HistoryWriter, InMemoryHistory, LocalHistory};
