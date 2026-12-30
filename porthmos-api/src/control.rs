//! Reads of the control plane: the inventory, the desired state, and queued work with its results. Sent only
//! to a Node that advertises `CAPABILITY`, after `hello`, one question and one answer per connection.
//! A set of its own, so that adding it breaks no match on `crate::Message`.

use porthmos_error::Error;
use porthmos_ops::Subject;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{code_like, invalid, parse, subject_claim, text};

/// The capability a Node advertises when it answers `control` and `tasks`.
pub const CAPABILITY: &str = "control";
/// The most items or tasks in one page. The sender also keeps a page under `MAX_MESSAGE_BYTES`.
pub const MAX_PER_PAGE: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    /// Reads the inventory and the desired state, one page at a time.
    Control {
        /// As in `Asking`.
        subject: Subject,
        /// The `next` of the last page; left out for the first.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<ItemKey>,
    },
    /// The answer to `control`.
    ControlPage {
        /// The newest desired state revision. If it differs between pages, read again from the first.
        revision: u64,
        /// At most `MAX_PER_PAGE`.
        items: Vec<Item>,
        /// Set when there is more.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next: Option<ItemKey>,
    },
    /// Reads queued work and its results, oldest first, one page at a time.
    Tasks {
        /// As in `Asking`.
        subject: Subject,
        /// The `next` of the last page; left out for the first.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<u64>,
    },
    /// The answer to `tasks`.
    TaskPage {
        /// By rising id, at most `MAX_PER_PAGE`.
        tasks: Vec<Task>,
        /// Set when there is more.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next: Option<u64>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    /// The inventory: a server the control plane looks after.
    Server,
    /// Something that should exist.
    Desired,
    /// Something the Node tries on a schedule (see `crate::checks`). Written through `crate::write`; a
    /// `control_page` leaves them out. A Node from before this kind cannot read it.
    Check,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemKey {
    pub kind: ItemKind,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub kind: ItemKind,
    pub name: String,
    /// The revision that last changed it.
    pub revision: u64,
    /// Holds `secret://` references, never a secret.
    pub body: Map<String, Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    Queued,
    Running,
    Done,
    Failed,
}

/// One piece of work a Node runs on its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    /// Rises with every task queued.
    pub id: u64,
    /// Such as `control.summary`.
    pub operation: String,
    /// Such as `user:ann`.
    pub queued_by: String,
    /// In milliseconds since the Unix epoch.
    pub queued_at: u64,
    pub state: TaskState,
    /// Set once `state` is `done` or `failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<u64>,
    /// The error code of a failed task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// What a done task returned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
}

/// A fact a Node's module announced. A hint, not the record of state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Its number since the Node started.
    pub seq: u64,
    /// When the Node received it, in milliseconds since the Unix epoch.
    pub at: u64,
    /// The module it happened in.
    pub source: String,
    /// Such as `module.stopped`: lower case, digits, `.` and `_`. Show an unknown one as it is.
    pub kind: String,
    /// The name of what it happened to; may be empty.
    pub about: String,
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
        Message::Control { subject, after } => {
            after.as_ref().map_or(Ok(()), |key| text("after.name", &key.name))?;
            subject_claim(subject)
        }
        Message::ControlPage { items, next, .. } => {
            if items.len() > MAX_PER_PAGE {
                return Err(invalid("too many items"));
            }
            next.as_ref().map_or(Ok(()), |key| text("next.name", &key.name))?;
            items.iter().try_for_each(|item| text("name", &item.name))
        }
        Message::Tasks { subject, .. } => subject_claim(subject),
        Message::TaskPage { tasks, next } => {
            if tasks.len() > MAX_PER_PAGE {
                return Err(invalid("too many tasks"));
            }
            // Out of order or a cursor behind the page would make a client repeat or skip tasks.
            let behind = next.is_some_and(|next| tasks.last().is_none_or(|last| last.id > next));
            if !tasks.is_sorted_by(|a, b| a.id < b.id) || behind {
                return Err(invalid("id does not rise up to next"));
            }
            tasks.iter().try_for_each(|task| {
                code_like("operation", &task.operation)?;
                text("queued_by", &task.queued_by)?;
                task.code.as_deref().map_or(Ok(()), |code| code_like("code", code))
            })
        }
    }
}
