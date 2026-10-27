//! The operations a transport can ask of the daemon.

use sietch_agents::{AgentError, Answer, FreeAgent, Query, QueryError};
use sietch_common::AgentId;

use crate::Served;

/// What the daemon does, for any transport to call: it answers the queries put to the agents it
/// serves.
#[derive(Debug, Clone)]
pub struct Daemon {
    agent: FreeAgent,
    served: Served,
}

/// Why the daemon did not take a query.
#[derive(Debug, thiserror::Error)]
pub enum DaemonError {
    /// The agent asked for is not one this daemon serves.
    #[error("this daemon does not serve {0}")]
    NotServed(AgentId),
    /// The query cannot be asked.
    #[error(transparent)]
    InvalidQuery(#[from] QueryError),
    /// The free agent could not start the query.
    #[error(transparent)]
    Agent(#[from] AgentError),
}

impl Daemon {
    /// A daemon answering for the `served` agents with `agent`.
    #[must_use]
    pub const fn new(agent: FreeAgent, served: Served) -> Self {
        Self { agent, served }
    }

    /// Ask `agent` the query `text`, and stream back the answer.
    ///
    /// # Errors
    /// [`DaemonError::NotServed`] when this daemon does not serve `agent`;
    /// [`DaemonError::InvalidQuery`] when `text` cannot be asked;
    /// [`DaemonError::Agent`] when the free agent cannot start the query.
    pub async fn query(
        &self,
        agent: AgentId,
        text: impl Into<String> + Send,
    ) -> Result<Answer, DaemonError> {
        if !self.served.contains(agent) {
            return Err(DaemonError::NotServed(agent));
        }
        let query = Query::parse(text)?;
        Ok(self.agent.query(agent, query).await?)
    }
}
