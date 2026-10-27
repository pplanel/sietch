//! Context: assembles each call to the model. The free agent has no continuous conversation
//! (ADR 0006), so every call is built from scratch: the agent's identity core as the stable
//! prefix, then the query. Nothing from an earlier call carries over, and the diary and the
//! history enter only as search results, which a later ticket adds.

use sietch_common::AgentId;
use sietch_identity::{Identity, IdentityError};
use sietch_model::ModelRequest;

/// Builds the call for a query to an agent.
#[derive(Debug, Clone)]
pub struct Context {
    identity: Identity,
}

/// Why a call could not be assembled.
#[derive(Debug, thiserror::Error)]
pub enum ContextError {
    /// The agent's identity could not be had, so there is no core to put in the prefix.
    #[error("could not load the identity core of {agent}")]
    Identity {
        agent: AgentId,
        #[source]
        source: IdentityError,
    },
}

impl Context {
    /// A context that draws the cores from `identity`.
    #[must_use]
    pub const fn new(identity: Identity) -> Self {
        Self { identity }
    }

    /// The call for `prompt`, asked of `agent`: the agent's core as the stable prefix, `prompt` as
    /// the whole conversation.
    ///
    /// # Errors
    ///
    /// [`ContextError::Identity`] when the agent's core cannot be loaded, for instance without
    /// the agent's key.
    pub async fn assemble(
        &self,
        agent: AgentId,
        prompt: &str,
    ) -> Result<ModelRequest, ContextError> {
        let core = self
            .identity
            .core(agent)
            .await
            .map_err(|source| ContextError::Identity { agent, source })?;
        Ok(ModelRequest::new(prompt).with_system(core.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sietch_identity::{Import, InMemoryIdentityStore};
    use sietch_secrets::{AgentKey, InMemorySecrets};

    use super::*;

    async fn context() -> Context {
        let secrets = InMemorySecrets::default()
            .with(AgentId::Liet, &AgentKey::generate())
            .with(AgentId::Duncan, &AgentKey::generate());
        let identity = Identity::new(
            Arc::new(InMemoryIdentityStore::default()),
            Arc::new(secrets),
        );
        for (agent, core, diary) in [
            (AgentId::Liet, "I am Liet.", "Liet's private moment"),
            (AgentId::Duncan, "I am Duncan.", "Duncan's private moment"),
        ] {
            identity
                .import(
                    agent,
                    Import {
                        core: core.into(),
                        diary: diary.into(),
                    },
                )
                .await
                .unwrap();
        }
        Context::new(identity)
    }

    #[tokio::test]
    async fn the_core_is_the_prefix_and_the_query_is_the_conversation() {
        let context = context().await;

        let call = context.assemble(AgentId::Liet, "Hi").await.unwrap();

        assert_eq!(call, ModelRequest::new("Hi").with_system("I am Liet."));
    }

    #[tokio::test]
    async fn every_query_starts_fresh_with_the_same_prefix() {
        let context = context().await;

        let first = context
            .assemble(AgentId::Liet, "first question")
            .await
            .unwrap();
        let second = context
            .assemble(AgentId::Liet, "second question")
            .await
            .unwrap();

        assert_eq!(second.prompt(), "second question");
        assert_eq!(second.system(), first.system());
        assert!(!second.system().unwrap().contains("first question"));
    }

    #[tokio::test]
    async fn an_agent_gets_its_own_core_and_never_a_diary() {
        let context = context().await;

        let duncan = context.assemble(AgentId::Duncan, "Hi").await.unwrap();

        assert_eq!(duncan.system(), Some("I am Duncan."));
        assert_eq!(duncan.prompt(), "Hi");
        for private in ["Liet", "private moment"] {
            assert!(!duncan.system().unwrap().contains(private));
            assert!(!duncan.prompt().contains(private));
        }
    }

    #[tokio::test]
    async fn an_agent_without_a_key_has_no_call() {
        let context = context().await;

        let result = context.assemble(AgentId::Thufir, "Hi").await;

        assert!(matches!(
            result,
            Err(ContextError::Identity {
                agent: AgentId::Thufir,
                ..
            })
        ));
    }
}
