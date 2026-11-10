//! The sietch desktop harness and dashboard, built on GPUI through `gpui-kit`.
//!
//! One crate, each part a module; a module that earns a boundary becomes a crate.

pub mod chat;
pub mod client;
pub mod screen;
pub mod screens;
pub mod shell;
pub mod theme;
pub mod ui;

pub use screen::{ScreenEntry, ScreenId, ScreenRegistry, Services};
pub use shell::Shell;
pub use theme::{Hex, Palette, Scheme, Theme};
