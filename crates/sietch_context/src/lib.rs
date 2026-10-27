//! Context: assembles each call to the model. The free agent has no continuous conversation
//! (ADR 0006), so every call is built from scratch: the agent's identity core as the stable
//! prefix, then the query. Nothing from an earlier call carries over, and the diary and the
//! history enter only as search results, which a later ticket adds.

use sietch_common::AgentId;
use sietch_identity::{Identity, IdentityError};
use sietch_model::{Message, ModelRequest};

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

    /// The call that continues `conversation` with `prompt`, asked of `agent`: the agent's core,
    /// then `note` when there is one (a session's objective, for instance), as the stable prefix.
    ///
    /// # Errors
    ///
    /// [`ContextError::Identity`] when the agent's core cannot be loaded.
    pub async fn continue_with(
        &self,
        agent: AgentId,
        conversation: &[Message],
        prompt: &str,
        note: Option<&str>,
    ) -> Result<ModelRequest, ContextError> {
        let core = self
            .identity
            .core(agent)
            .await
            .map_err(|source| ContextError::Identity { agent, source })?;
        let system = note.map_or_else(
            || core.as_str().to_owned(),
            |note| format!("{}\n\n{note}", core.as_str()),
        );
        let mut messages = conversation.to_vec();
        messages.push(Message::User(prompt.to_owned()));
        Ok(ModelRequest::from_messages(messages).with_system(system))
    }
}

#[cfg(test)]
mod tests {
    use sietch_model::Message;

    use super::*;

    async fn context() -> Context {
        let imported = [
            (AgentId::Liet, "I am Liet."),
            (AgentId::Duncan, "I am Duncan."),
        ];
        Context::new(test_support::identity(&imported, &[]).await.unwrap())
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

        assert_eq!(second.messages(), [Message::User("second question".into())]);
        assert_eq!(second.system(), first.system());
        assert!(!second.system().unwrap().contains("first question"));
    }

    #[tokio::test]
    async fn an_agent_gets_its_own_core_and_never_a_diary() {
        let context = context().await;

        let duncan = context.assemble(AgentId::Duncan, "Hi").await.unwrap();

        assert_eq!(duncan.system(), Some("I am Duncan."));
        assert_eq!(duncan.messages(), [Message::User("Hi".into())]);
        for private in ["Liet", "private moment"] {
            assert!(!duncan.system().unwrap().contains(private));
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
