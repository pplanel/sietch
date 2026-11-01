//! Each registered service's place in the runtime state: `services/<id>/spec` (what it is),
//! `services/<id>/lifecycle` (how it is running) and `services/<id>/data/…` (its own).

use std::fmt;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sietch_state::{Expected, Key, KeyError, State, StateError, Version};

use super::Health;

/// Where the services sit in the runtime state.
pub const SERVICES: &str = "services";

/// A registered service, as the registry named it: the service's name and a number, `chat#1`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ServiceId(String);

impl ServiceId {
    pub(crate) fn new(name: &str, number: u64) -> Self {
        Self(format!("{name}#{number}"))
    }

    /// The id as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The key of `part` (`spec`, `lifecycle`, `data`) of this service in the runtime state.
    pub(crate) fn key(&self, part: &str) -> Result<Key, KeyError> {
        Key::parse(&format!("{SERVICES}/{}/{part}", self.0))
    }
}

impl fmt::Display for ServiceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// How a registered service is running, as the runtime state records it: written on each change,
/// not on each heartbeat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lifecycle {
    /// Where it is; written beside the generation, as `{"state": "running", "health": …}`.
    #[serde(flatten)]
    pub state: LifecycleState,
    /// Which run of it this is: one more each time the supervisor starts it.
    pub generation: u64,
}

/// Where a service's run is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LifecycleState {
    /// Started, not ready yet.
    Starting,
    /// Ready, and doing as the health says.
    Running {
        /// How it is doing.
        health: Health,
    },
    /// A task that ran to its end.
    Done,
    /// It ended on its own: it failed, panicked, or a long-running service stopped.
    Failed {
        /// Why.
        reason: String,
    },
    /// The supervisor stopped it.
    Stopped,
}

/// A service's own part of the runtime state, `services/<id>/data/…`: the service reads and writes
/// paths under it, and nothing else.
#[derive(Debug, Clone)]
pub struct ServiceState {
    state: State,
    prefix: Key,
}

/// Why a service's state could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum ServiceStateError {
    /// The path is not a valid part of a key.
    #[error("invalid path in the service's state")]
    Key(#[from] KeyError),
    /// The runtime state refused the operation.
    #[error("the runtime state refused the operation")]
    State(#[from] StateError),
}

impl ServiceState {
    pub(crate) fn new(state: State, id: &ServiceId) -> Result<Self, KeyError> {
        Ok(Self {
            state,
            prefix: id.key("data")?,
        })
    }

    /// The value at `path` and its version, if any.
    ///
    /// # Errors
    /// [`ServiceStateError`] when `path` is not a key, or the stored value is not a `T`.
    pub fn get<T: DeserializeOwned>(
        &self,
        path: &str,
    ) -> Result<Option<(T, Version)>, ServiceStateError> {
        Ok(self.state.snapshot().get(&self.key(path)?)?)
    }

    /// Store `value` at `path` if it holds what `expected` says; the new version.
    ///
    /// # Errors
    /// [`ServiceStateError`] when `path` is not a key, or the state refuses the write.
    pub async fn put<T: Serialize + Sync>(
        &self,
        path: &str,
        value: &T,
        expected: Expected,
    ) -> Result<Version, ServiceStateError> {
        let key = self.key(path)?;
        Ok(self.state.put(&key, value, expected).await?)
    }

    /// Remove `path` if it holds what `expected` says.
    ///
    /// # Errors
    /// [`ServiceStateError`] when `path` is not a key, or the state refuses the removal.
    pub async fn delete(&self, path: &str, expected: Expected) -> Result<(), ServiceStateError> {
        let key = self.key(path)?;
        self.state.delete(&key, expected).await?;
        Ok(())
    }

    fn key(&self, path: &str) -> Result<Key, KeyError> {
        Key::parse(&format!("{}/{path}", self.prefix))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_lifecycle_is_written_flat_and_read_back() -> anyhow::Result<()> {
        let running = Lifecycle {
            state: LifecycleState::Running {
                health: Health::degraded("slow disk"),
            },
            generation: 3,
        };
        let written = serde_json::to_value(&running)?;
        assert_eq!(
            written,
            json!({
                "state": "running",
                "health": {"status": "degraded", "reason": "slow disk"},
                "generation": 3,
            })
        );
        assert_eq!(serde_json::from_value::<Lifecycle>(written)?, running);
        Ok(())
    }
}
