use serde::{Deserialize, Serialize};
use sietch_common::Timestamp;

use super::TurnEvent;

/// One thing that happened in a session, as the daemon replays it: what Pedro said, or an event of
/// a turn, each with the moment it happened.
///
/// `proposed`: `GET /sessions/{id}/events`, the turn stream with replay, which lets a screen show a
/// session's history when it opens. The daemon keeps the history (diary and ledger) but serves
/// none of it today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Replay {
    /// Pedro said something, which began a turn.
    User {
        /// What he said.
        text: String,
        /// When.
        at: Timestamp,
    },
    /// An event of a turn.
    Event {
        /// The event, as the stream sent it.
        event: TurnEvent,
        /// When.
        at: Timestamp,
    },
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_replayed_item_has_its_kind_and_its_moment() {
        let user = Replay::User {
            text: "hi".to_owned(),
            at: Timestamp::from_unix_millis(5),
        };
        let json = serde_json::to_value(&user).expect("serializes");
        assert_eq!(json, json!({"kind": "user", "text": "hi", "at": 5}));

        let event = Replay::Event {
            event: TurnEvent::Done,
            at: Timestamp::from_unix_millis(6),
        };
        let json = serde_json::to_value(&event).expect("serializes");
        assert_eq!(
            json,
            json!({"kind": "event", "event": {"event": "done"}, "at": 6})
        );
        assert_eq!(
            serde_json::from_value::<Replay>(json).expect("parses"),
            event
        );
    }
}
