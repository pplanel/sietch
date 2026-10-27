//! Which agents a daemon serves: the ones whose identity it can open.

use std::collections::BTreeSet;

use sietch_common::{AgentId, error_chain};
use sietch_identity::{Identity, IdentityError};

/// The agents this daemon answers for. An agent is served only if its identity opens, so a daemon
/// without an agent's key never runs that agent and its identity is never exposed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Served(BTreeSet<AgentId>);

/// Why a daemon cannot serve what it was asked to.
#[derive(Debug, thiserror::Error)]
pub enum ServedError {
    /// The one agent the daemon was started for cannot be served.
    #[error("cannot serve {agent}")]
    Unavailable {
        /// The agent.
        agent: AgentId,
        /// Why its identity does not open.
        #[source]
        source: IdentityError,
    },
    /// Hosting all the agents, none of them can be served.
    #[error("cannot serve any agent: none has both its key and its identity")]
    Nobody,
}

impl Served {
    /// The agents among `only`, or among all of them when it is `None`, whose identity opens.
    /// An agent that cannot be served is skipped, and logged, when the daemon hosts them all.
    ///
    /// # Errors
    /// [`ServedError::Unavailable`] when `only` names an agent that cannot be served;
    /// [`ServedError::Nobody`] when hosting all and not one can.
    pub async fn resolve(identity: &Identity, only: Option<AgentId>) -> Result<Self, ServedError> {
        let candidates = only.map_or_else(|| AgentId::ALL.to_vec(), |agent| vec![agent]);
        let mut served = BTreeSet::new();
        for agent in candidates {
            match identity.core(agent).await {
                Ok(_core) => {
                    served.insert(agent);
                }
                Err(source) if only.is_some() => {
                    return Err(ServedError::Unavailable { agent, source });
                }
                Err(source) => {
                    tracing::warn!(%agent, reason = %error_chain(&source), "not serving this agent");
                }
            }
        }
        if served.is_empty() {
            return Err(ServedError::Nobody);
        }
        Ok(Self(served))
    }

    /// Whether this daemon serves `agent`.
    #[must_use]
    pub fn contains(&self, agent: AgentId) -> bool {
        self.0.contains(&agent)
    }

    /// The served agents, in a fixed order.
    pub fn agents(&self) -> impl Iterator<Item = AgentId> + '_ {
        self.0.iter().copied()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sietch_identity::{Import, InMemoryIdentityStore};
    use sietch_secrets::{AgentKey, InMemorySecrets};

    use super::*;

    /// Liet and Duncan have a key and an identity; Thufir has a key but nothing imported.
    async fn identity() -> Identity {
        let secrets = InMemorySecrets::default()
            .with(AgentId::Liet, &AgentKey::generate())
            .with(AgentId::Duncan, &AgentKey::generate())
            .with(AgentId::Thufir, &AgentKey::generate());
        let identity = Identity::new(
            Arc::new(InMemoryIdentityStore::default()),
            Arc::new(secrets),
        );
        for agent in [AgentId::Liet, AgentId::Duncan] {
            let import = Import {
                core: format!("I am {agent}."),
                diary: String::new(),
            };
            identity.import(agent, import).await.unwrap();
        }
        identity
    }

    fn served(agents: impl IntoIterator<Item = AgentId>) -> Served {
        Served(agents.into_iter().collect())
    }

    #[tokio::test]
    async fn hosting_all_serves_the_agents_whose_identity_opens() {
        let served_now = Served::resolve(&identity().await, None).await.unwrap();
        assert_eq!(served_now, served([AgentId::Liet, AgentId::Duncan]));
    }

    #[tokio::test]
    async fn started_for_one_agent_serves_only_that_one() {
        let served_now = Served::resolve(&identity().await, Some(AgentId::Duncan))
            .await
            .unwrap();
        assert_eq!(served_now, served([AgentId::Duncan]));
        assert!(!served_now.contains(AgentId::Liet));
    }

    #[tokio::test]
    async fn started_for_an_agent_that_cannot_be_served_is_an_error() {
        let result = Served::resolve(&identity().await, Some(AgentId::Thufir)).await;
        assert!(matches!(
            result,
            Err(ServedError::Unavailable {
                agent: AgentId::Thufir,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn serving_nobody_is_an_error() {
        let empty = Identity::new(
            Arc::new(InMemoryIdentityStore::default()),
            Arc::new(InMemorySecrets::default()),
        );
        assert!(matches!(
            Served::resolve(&empty, None).await,
            Err(ServedError::Nobody)
        ));
    }
}
