//! Secrets: where each agent's key comes from, and the crypto that key unlocks. The core depends
//! on [`SecretStorage`]; [`KeyFiles`] is the v1 implementation and [`InMemorySecrets`] the one for
//! tests. [`AgentKey`] seals and opens data, so `age` appears nowhere else.

mod agent_key;
mod secret_storage;

pub use agent_key::{AgentKey, InvalidKey, OpenError, SealError};
pub use secret_storage::{InMemorySecrets, KeyFiles, SecretError, SecretStorage};
