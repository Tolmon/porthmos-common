//! Silencing one check without sending its entry, which `control_page` leaves out. Sent only to a Node that
//! advertises `CAPABILITY`, after `hello`, one question and one answer per connection; a Node that refuses answers
//! `refused` instead. Whether the peer may, and how far ahead, is the Node's to decide.
//! A set of its own, like `crate::control`.

use porthmos_error::Error;
use porthmos_ops::Subject;
use serde::{Deserialize, Serialize};

use crate::{invalid, parse, subject_claim, text};

/// The capability a Node advertises when it answers `silence_check`.
pub const CAPABILITY: &str = "silence";

/// `operation_id` and `epoch` are as in `crate::Message::Request`: the same id is never run twice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    /// Sets `silence_until` of the check `name` and nothing else of it.
    SilenceCheck {
        /// As in `Asking`.
        subject: Subject,
        operation_id: String,
        epoch: u64,
        name: String,
        /// Such as `2026-12-31T06:00:00Z`, ahead of the Node's clock.
        until: String,
    },
    /// The answer to `silence_check`.
    CheckSilenced {
        operation_id: String,
        /// The desired state revision after the change.
        revision: u64,
    },
}

pub fn decode(bytes: &[u8]) -> Result<Message, Error> {
    let message = parse(bytes)?;
    check(&message)?;
    Ok(message)
}

pub fn encode(message: &Message) -> Result<Vec<u8>, Error> {
    check(message)?;
    serde_json::to_vec(message).map_err(invalid)
}

fn check(message: &Message) -> Result<(), Error> {
    match message {
        Message::SilenceCheck { subject, operation_id, name, until, .. } => {
            text("operation_id", operation_id)?;
            text("name", name)?;
            text("until", until)?;
            subject_claim(subject)
        }
        Message::CheckSilenced { operation_id, .. } => text("operation_id", operation_id),
    }
}

#[cfg(test)]
mod tests {
    use porthmos_ops::SubjectKind;

    use super::*;

    #[test]
    fn the_messages_are_as_clients_write_them_and_are_bounded() {
        let line = br#"{"type":"silence_check","subject":{"kind":"user","id":"ann"},"operation_id":"1","epoch":0,"name":"web","until":"2027-01-02T00:00:00Z"}"#;
        let asked = Message::SilenceCheck {
            subject: Subject::new(SubjectKind::User, "ann"),
            operation_id: "1".into(),
            epoch: 0,
            name: "web".into(),
            until: "2027-01-02T00:00:00Z".into(),
        };
        assert_eq!(decode(line).unwrap(), asked);
        let answer = br#"{"type":"check_silenced","operation_id":"1","revision":2}"#;
        assert_eq!(decode(answer).unwrap(), Message::CheckSilenced { operation_id: "1".into(), revision: 2 });
        let bad = Message::CheckSilenced { operation_id: "a\nb".into(), revision: 1 };
        assert!(encode(&bad).is_err());
    }
}
