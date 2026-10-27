//! Tools, a primitive: the base tools an agent always has (read, write, edit, search, list,
//! shell), fixed in the tool list (ADR 0003). They act on a machine through [`LocalSystem`], the
//! interface the Proxy service exposes: in process for the daemon's own machine, remote for the
//! others once the Proxy speaks across daemons (ticket 14).

mod in_memory;
mod local;
mod system;
mod tools;

pub use in_memory::InMemorySystem;
pub use local::LocalMachine;
pub use system::{CommandOutput, DirEntry, LocalSystem, SearchMatch};
pub use tools::{Prepared, ToolError, Tools};
