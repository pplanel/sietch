use serde::{Deserialize, Serialize};

/// Where a session stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum Stage {
    /// The agent works toward the objective.
    Working,
    /// The agent says the objective is accomplished; the session waits for whoever opened it.
    EndProposed {
        /// What the agent says was done.
        summary: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stage_is_tagged_and_a_proposed_end_carries_its_summary() {
        assert_eq!(
            serde_json::to_value(Stage::Working).expect("serializes"),
            serde_json::json!({"stage": "working"})
        );
        let proposed = Stage::EndProposed {
            summary: "wrote the guide".to_owned(),
        };
        let json = serde_json::to_value(&proposed).expect("serializes");
        assert_eq!(
            json,
            serde_json::json!({"stage": "end_proposed", "summary": "wrote the guide"})
        );
        assert_eq!(
            serde_json::from_value::<Stage>(json).expect("parses"),
            proposed
        );
    }
}
