use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

/// One of the three agents. The set is closed: agents are unique and never duplicated
/// (ADR 0001), so a name outside it is an error, not a new agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentId {
    /// Liet.
    Liet,
    /// Duncan.
    Duncan,
    /// Thufir.
    Thufir,
}

impl AgentId {
    /// Every agent, in a fixed order.
    pub const ALL: [Self; 3] = [Self::Liet, Self::Duncan, Self::Thufir];

    /// The lowercase name used on the wire, in file names and in config.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Liet => "liet",
            Self::Duncan => "duncan",
            Self::Thufir => "thufir",
        }
    }
}

impl fmt::Display for AgentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A name that is none of Liet, Duncan or Thufir.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown agent {0:?}: expected liet, duncan or thufir")]
pub struct UnknownAgent(String);

impl FromStr for AgentId {
    type Err = UnknownAgent;

    /// Parses the lowercase name; any other spelling is refused.
    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|agent| agent.as_str() == name)
            .ok_or_else(|| UnknownAgent(name.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agent_round_trips_through_its_name() {
        for agent in AgentId::ALL {
            assert_eq!(agent.to_string().parse(), Ok(agent));
        }
    }

    #[test]
    fn a_name_outside_the_three_is_refused() {
        assert_eq!("paul".parse::<AgentId>(), Err(UnknownAgent("paul".into())));
        assert!("Liet".parse::<AgentId>().is_err());
    }

    #[test]
    fn serializes_as_its_lowercase_name() {
        assert_eq!(
            serde_json::to_string(&AgentId::Thufir).unwrap(),
            "\"thufir\""
        );
        assert_eq!(
            serde_json::from_str::<AgentId>("\"duncan\"").unwrap(),
            AgentId::Duncan
        );
    }
}
