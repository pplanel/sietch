use std::fmt;

use serde::{Deserialize, Serialize};

/// Who opened a session, and so who confirms its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Opener {
    /// Pedro, over the API.
    Pedro,
    /// The free agent of the session's own agent.
    FreeAgent,
}

impl fmt::Display for Opener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Pedro => "Pedro",
            Self::FreeAgent => "the agent's free agent",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_opener_is_written_in_snake_case() {
        assert_eq!(
            serde_json::to_string(&Opener::FreeAgent).expect("serializes"),
            "\"free_agent\""
        );
        assert_eq!(
            serde_json::from_str::<Opener>("\"pedro\"").expect("parses"),
            Opener::Pedro
        );
    }

    #[test]
    fn an_opener_reads_as_a_name_in_messages() {
        assert_eq!(Opener::Pedro.to_string(), "Pedro");
        assert_eq!(Opener::FreeAgent.to_string(), "the agent's free agent");
    }
}
