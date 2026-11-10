//! What the Chat shows, before it is drawn: the transcript of a session built from the events of
//! its turns, and the rows it groups into.
//!
//! Nothing here imports `gpui`; the screen and the activity panel render from these types.

pub mod activity;
pub mod tool;
pub mod totals;
pub mod transcript;

pub use activity::{Activity, ActivityState, Row, Step, rows};
pub use tool::{ToolKind, headline, input_text};
pub use totals::{Totals, cost_text};
pub use transcript::{Entry, Said, ToolEntry, ToolState, Transcript, UnknownCall};
