//! Where a value sits in the state.

use std::fmt;

/// A path in the state: non-empty segments separated by `/`, such as `session/3f2a`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key(String);

/// Why a text is not a [`Key`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0:?} is not a state key: it needs non-empty segments separated by `/`")]
pub struct KeyError(String);

impl Key {
    /// `text` as a key.
    ///
    /// # Errors
    /// [`KeyError`] when `text` is empty or has an empty segment.
    pub fn parse(text: &str) -> Result<Self, KeyError> {
        if text.split('/').any(str::is_empty) {
            return Err(KeyError(text.to_owned()));
        }
        Ok(Self(text.to_owned()))
    }

    /// The key as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether this key is `prefix` or sits under it.
    #[must_use]
    pub fn is_under(&self, prefix: &Self) -> bool {
        self.0
            .strip_prefix(&prefix.0)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
