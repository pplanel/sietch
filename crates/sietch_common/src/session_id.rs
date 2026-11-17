use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Identifies one session, across the runtime state, history and observability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionId(Uuid);

/// A text that is not a session id.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0:?} is not a session id")]
pub struct NotASessionId(pub String);

impl SessionId {
    /// A new, random id. Never fails.
    #[must_use]
    pub fn random() -> Self {
        Self(Uuid::new_v4())
    }

    /// The session written `text`, as listed.
    ///
    /// # Errors
    /// [`NotASessionId`] when `text` is not a session id.
    pub fn parse(text: &str) -> Result<Self, NotASessionId> {
        Uuid::parse_str(text)
            .map(Self)
            .map_err(|_| NotASessionId(text.to_owned()))
    }
}

impl fmt::Display for SessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_reads_back_from_its_text() {
        let id = SessionId::random();
        assert_eq!(SessionId::parse(&id.to_string()), Ok(id));
        assert!(SessionId::parse("liet").is_err());
    }

    #[test]
    fn an_id_serializes_transparently_as_its_text() {
        let id = SessionId::random();
        let json = serde_json::to_string(&id).expect("serialize");
        assert_eq!(json, format!("\"{id}\""));
        let back: SessionId = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, id);
    }
}
