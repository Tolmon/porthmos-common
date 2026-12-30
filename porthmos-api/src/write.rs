//! Changes to the control plane: desired state, the inventory and queued work. Sent only to a Node that
//! advertises `CAPABILITY`, after `hello`, one question and one answer per connection; a Node that refuses
//! answers `refused` instead. Whether the peer may write is the Node's to decide. A secret is set and deleted
//! here and never read back.
//! A set of its own, like `crate::control`.

use porthmos_error::Error;
use porthmos_ops::Subject;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zeroize::Zeroize;

use crate::{code_like, control::ItemKind, invalid, parse, subject_claim, text};

/// The capability a Node advertises when it answers `set_item`, `remove_item` and `queue_task`.
pub const CAPABILITY: &str = "write";
/// The capability a Node advertises when it answers `set_secret` and `delete_secret`.
pub const SECRET_CAPABILITY: &str = "secret_write";

/// The longest `secret://` reference: three names of 63 bytes.
pub const MAX_REFERENCE_BYTES: usize = 200;

/// A secret value on its way to the Node: `Debug` shows nothing of it and it is wiped when dropped.
///
/// The encoded message and the parser's buffers hold it too; both ends must wipe those.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SecretText(String);

impl SecretText {
    pub fn new(value: String) -> Self {
        Self(value)
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for SecretText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretText(..)")
    }
}

impl Drop for SecretText {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// `operation_id` and `epoch` are as in `crate::Message::Request`: the same id is never run twice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    /// Records `body` as the server entry or desired state `name`.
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
    /// Stores `value` as a new version of the secret `reference`.
    SetSecret {
        /// As in `Asking`.
        subject: Subject,
        operation_id: String,
        epoch: u64,
        /// Such as `secret://shop/prod/db-password`.
        reference: String,
        value: SecretText,
    },
    /// Removes every version of the secret.
    DeleteSecret {
        /// As in `Asking`.
        subject: Subject,
        operation_id: String,
        epoch: u64,
        reference: String,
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
    /// The answer to `set_secret`.
    SecretSet {
        operation_id: String,
        /// Higher after every change of the secret.
        version: u64,
    },
    /// The answer to `delete_secret`.
    SecretDeleted { operation_id: String },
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
        Message::SetSecret { subject, operation_id, reference, .. }
        | Message::DeleteSecret { subject, operation_id, reference, .. } => {
            text("operation_id", operation_id)?;
            // Only its shape as text: whether it names a secret is the Node's to say, and to record.
            if reference.is_empty() || reference.len() > MAX_REFERENCE_BYTES || reference.chars().any(char::is_control)
            {
                return Err(invalid("reference is empty, too long or holds a control character"));
            }
            subject_claim(subject)
        }
        Message::Changed { operation_id, .. }
        | Message::TaskQueued { operation_id, .. }
        | Message::SecretSet { operation_id, .. }
        | Message::SecretDeleted { operation_id } => text("operation_id", operation_id),
    }
}
