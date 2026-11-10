//! The sietch desktop harness and dashboard, built on GPUI through `gpui-kit`.
//!
//! One crate, each part a module; a module that earns a boundary becomes a crate.

pub mod client;
pub mod shell;
pub mod theme;

pub use shell::Shell;
pub use theme::{Hex, Palette, Scheme};
