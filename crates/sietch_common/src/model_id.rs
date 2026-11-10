use std::fmt;

use serde::{Deserialize, Serialize};

/// The name a provider knows a model by, such as `claude-opus-5-5`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ModelId(String);

impl ModelId {
    /// The model named `id`.
    ///
    /// # Errors
    /// [`ModelIdError`] when `id` is empty or holds whitespace.
    pub fn parse(id: impl Into<String>) -> Result<Self, ModelIdError> {
        let id = id.into();
        if id.is_empty() || id.chars().any(char::is_whitespace) {
            return Err(ModelIdError(id));
        }
        Ok(Self(id))
    }

    /// The name, as the provider knows it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ModelId {
    type Error = ModelIdError;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        Self::parse(id)
    }
}

impl From<ModelId> for String {
    fn from(id: ModelId) -> Self {
        id.0
    }
}

impl fmt::Display for ModelId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A model id that is empty or holds whitespace.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid model id {0:?}: it must be non-empty, without whitespace")]
pub struct ModelIdError(String);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_id_refuses_empty_and_whitespace() {
        assert!(ModelId::parse("").is_err());
        assert!(ModelId::parse("claude opus").is_err());
        assert_eq!(
            ModelId::parse("claude-opus-5-5").unwrap().as_str(),
            "claude-opus-5-5"
        );
    }

    #[test]
    fn model_id_validates_when_deserialized() {
        assert!(serde_json::from_str::<ModelId>("\"\"").is_err());
        assert_eq!(
            serde_json::from_str::<ModelId>("\"claude-opus-5-5\"").unwrap(),
            ModelId::parse("claude-opus-5-5").unwrap()
        );
    }
}
