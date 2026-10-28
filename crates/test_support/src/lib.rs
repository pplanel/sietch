//! Fixtures shared by the tests of several crates (CONVENTIONS §13). Test code only: it is never a
//! regular dependency, so it reports failures with `anyhow` and the tests unwrap them.

mod server;

use std::sync::Arc;

pub use server::LocalServer;
use sietch_common::AgentId;
use sietch_identity::{Identity, Import, InMemoryIdentityStore};
use sietch_model::ModelId;
use sietch_observability::{ModelPrice, PriceTable, UsdPerMillionTokens};
use sietch_secrets::{AgentKey, InMemorySecrets};

/// The model the tests call.
///
/// # Errors
/// Never in practice: the name is valid.
pub fn model_id() -> anyhow::Result<ModelId> {
    Ok(ModelId::parse("claude-opus-5-5")?)
}

/// What [`model_id`] costs: 5, 25, 0.50 and 6.25 dollars per million input, output, cache read
/// and cache write tokens.
///
/// # Errors
/// Never in practice: the prices are valid.
pub fn prices() -> anyhow::Result<PriceTable> {
    let price = UsdPerMillionTokens::parse;
    Ok(PriceTable::default().with(
        model_id()?,
        ModelPrice {
            input: price("5")?,
            output: price("25")?,
            cache_read: price("0.50")?,
            cache_write: price("6.25")?,
        },
    ))
}

/// An identity in memory, with keys for the agents in `imported` and `keyed_only`.
///
/// Each agent in `imported` has its core imported, with a diary reading "<agent>'s private
/// moment". Each agent in `keyed_only` has a key but nothing imported. Every other agent has
/// neither.
///
/// # Errors
/// [`anyhow::Error`] if an import fails, which it cannot for distinct agents.
pub async fn identity(
    imported: &[(AgentId, &str)],
    keyed_only: &[AgentId],
) -> anyhow::Result<Identity> {
    let keyed = imported
        .iter()
        .map(|&(agent, _core)| agent)
        .chain(keyed_only.iter().copied());
    let mut secrets = InMemorySecrets::default();
    for agent in keyed {
        secrets = secrets.with(agent, &AgentKey::generate());
    }
    let identity = Identity::new(
        Arc::new(InMemoryIdentityStore::default()),
        Arc::new(secrets),
    );
    for &(agent, core) in imported {
        let import = Import {
            core: core.into(),
            diary: format!("{agent}'s private moment"),
        };
        identity.import(agent, import).await?;
    }
    Ok(identity)
}
