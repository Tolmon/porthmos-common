//! Changes to the Node's secrets. Sent only to a Node that advertises `CAPABILITY`, after `hello`, one question and
//! one answer per connection; a Node that refuses answers `refused` instead. Whether the peer may is the Node's
//! to decide. A secret is set and deleted here and never read back.
//! A set of its own, like `crate::write`.

use porthmos_error::Error;
use porthmos_ops::Subject;
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::{invalid, parse, subject_claim, text};

/// The capability a Node advertises when it answers `set_secret` and `delete_secret`.
pub const CAPABILITY: &str = "secret_write";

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
        Message::SecretSet { operation_id, .. } | Message::SecretDeleted { operation_id } => {
            text("operation_id", operation_id)
        }
    }
}
