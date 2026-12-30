//! Changes to the control plane: desired state, the inventory and queued work. Sent only to a Node that
//! advertises `CAPABILITY`, after `hello`, one question and one answer per connection; a Node that refuses
//! answers `refused` instead. Whether the peer may write is the Node's to decide. There is no write for a secret.
//! A set of its own, like `crate::control`.

use porthmos_error::Error;
use porthmos_ops::Subject;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{code_like, control::ItemKind, invalid, parse, subject_claim, text};

/// The capability a Node advertises when it answers `set_item`, `remove_item` and `queue_task`.
pub const CAPABILITY: &str = "write";

/// `operation_id` and `epoch` are as in `crate::Message::Request`: the same id is never run twice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    /// Records `body` as the server entry, desired state or check `name`.
    SetItem {
        /// As in `Asking`.
        subject: Subject,
        operation_id: String,
        epoch: u64,
        kind: ItemKind,
        name: String,
        /// Holds `secret://` references, never a secret.
        body: Map<String, Value>,
    },
    RemoveItem {
        /// As in `Asking`.
        subject: Subject,
        operation_id: String,
        epoch: u64,
        kind: ItemKind,
        name: String,
    },
    /// Queues work for the Node to run.
    QueueTask {
        /// As in `Asking`.
        subject: Subject,
        operation_id: String,
        epoch: u64,
        /// Such as `control.summary`.
        operation: String,
    },
    /// The answer to `set_item` and `remove_item`.
    Changed {
        operation_id: String,
        /// The desired state revision after the change.
        revision: u64,
    },
    /// The answer to `queue_task`.
    TaskQueued {
        operation_id: String,
        /// The task's id, as `control::Task` shows it.
        task: u64,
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
        Message::SetItem { subject, operation_id, name, .. }
        | Message::RemoveItem { subject, operation_id, name, .. } => {
            text("operation_id", operation_id)?;
            text("name", name)?;
            subject_claim(subject)
        }
        Message::QueueTask { subject, operation_id, operation, .. } => {
            text("operation_id", operation_id)?;
            code_like("operation", operation)?;
            subject_claim(subject)
        }
        Message::Changed { operation_id, .. } | Message::TaskQueued { operation_id, .. } => {
            text("operation_id", operation_id)
        }
    }
}
