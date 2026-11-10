//! What a screen is, and the registry the shell lists them from.
//!
//! A new screen is one module that builds a view and registers an entry; the shell does not change.

use std::{fmt, sync::Arc};

use gpui_kit::{AnyView, App, Window};
use sietch_common::Clock;

use crate::client::Client;

/// What a screen needs from the app to build itself.
#[derive(Debug, Clone)]
pub struct Services {
    /// The daemon the screen reads from and writes to.
    pub client: Arc<dyn Client>,
    /// The time the screens stamp what they show with: the system clock, or a fixed one in tests.
    pub clock: Arc<dyn Clock>,
}

/// The name a screen is registered and switched to by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ScreenId(pub &'static str);

/// Builds the view of a screen.
pub type Build = fn(&Services, &mut Window, &mut App) -> AnyView;

/// One screen the shell can show.
#[derive(Clone, Copy)]
pub struct ScreenEntry {
    /// The name it is switched to by.
    pub id: ScreenId,
    /// What the sidebar calls it.
    pub title: &'static str,
    /// Makes its view, once, the first time it is shown.
    pub build: Build,
}

impl fmt::Debug for ScreenEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScreenEntry")
            .field("id", &self.id)
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

/// Two screens registered under one id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a screen is already registered as {0:?}")]
pub struct DuplicateScreen(pub ScreenId);

/// The screens, in the order they were registered, which is the order of the sidebar.
#[derive(Debug, Clone, Default)]
pub struct ScreenRegistry {
    entries: Vec<ScreenEntry>,
}

impl ScreenRegistry {
    /// A registry with no screens.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Add `entry` after the ones already registered.
    ///
    /// # Errors
    /// [`DuplicateScreen`] when its id is taken.
    pub fn register(&mut self, entry: ScreenEntry) -> Result<(), DuplicateScreen> {
        if self.get(entry.id).is_some() {
            return Err(DuplicateScreen(entry.id));
        }
        self.entries.push(entry);
        Ok(())
    }

    /// The screens, in registration order.
    #[must_use]
    pub fn entries(&self) -> &[ScreenEntry] {
        &self.entries
    }

    /// The screen registered as `id`.
    #[must_use]
    pub fn get(&self, id: ScreenId) -> Option<&ScreenEntry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// The first screen registered: the one shown when the app opens.
    #[must_use]
    pub fn first(&self) -> Option<&ScreenEntry> {
        self.entries.first()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &'static str) -> ScreenEntry {
        ScreenEntry {
            id: ScreenId(id),
            title: id,
            build: |_, _, _| unreachable!("the registry never builds"),
        }
    }

    #[test]
    fn screens_keep_the_order_they_were_registered_in() {
        let mut registry = ScreenRegistry::new();
        registry.register(entry("health")).expect("registers");
        registry.register(entry("chat")).expect("registers");

        let ids: Vec<_> = registry.entries().iter().map(|entry| entry.id.0).collect();
        assert_eq!(ids, ["health", "chat"]);
        assert_eq!(
            registry.first().map(|entry| entry.id),
            Some(ScreenId("health"))
        );
    }

    #[test]
    fn an_id_registers_once() {
        let mut registry = ScreenRegistry::new();
        registry.register(entry("health")).expect("registers");

        assert_eq!(
            registry.register(entry("health")),
            Err(DuplicateScreen(ScreenId("health")))
        );
        assert_eq!(registry.entries().len(), 1);
    }

    #[test]
    fn a_screen_is_found_by_its_id() {
        let mut registry = ScreenRegistry::new();
        registry.register(entry("health")).expect("registers");

        assert!(registry.get(ScreenId("health")).is_some());
        assert!(registry.get(ScreenId("chat")).is_none());
        assert!(ScreenRegistry::new().first().is_none());
    }
}
