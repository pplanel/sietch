//! What the Chat shows, before it is drawn: the transcript of a session built from the events of
//! its turns, and the rows it groups into.
//!
//! Nothing here imports `gpui`; the screen and the activity panel render from these types.

pub mod activity;
pub mod tool;
pub mod transcript;

pub use activity::{Activity, ActivityState, Row, Step, rows};
pub use tool::{ToolKind, headline};
pub use transcript::{Entry, ToolEntry, ToolState, Transcript, UnknownCall};
