//! The messages between a Porthmos Node and its clients: one JSON object each, with their own wire version.
//!
//! The other side is not trusted: `decode` bounds the size before parsing and checks every field.

use std::ops::RangeInclusive;

use porthmos_error::Error;
use porthmos_ops::Subject;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The newest wire version spoken here. Bumped only when an older peer can no longer read the messages.
pub const API_VERSION: u32 = 1;
/// The wire versions spoken here.
pub const API_VERSIONS: RangeInclusive<u32> = 1..=API_VERSION;

/// The longest message. A transport must stop reading here too, or the cap protects no memory.
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;
/// The longest text in a message: a version, a capability, an identity.
pub const MAX_TEXT_BYTES: usize = 128;
pub const MAX_CAPABILITIES: usize = 256;
/// The most events in one `event_batch`. A full batch of the longest events fits in `MAX_MESSAGE_BYTES`.
pub const MAX_EVENTS_PER_BATCH: usize = 64;
/// The capability a Node advertises when it answers `events`.
pub const EVENTS_CAPABILITY: &str = "events";
/// The most items or tasks in one page. The sender also keeps a page under `MAX_MESSAGE_BYTES`.
pub const MAX_PER_PAGE: usize = 64;
/// The capability a Node advertises when it answers `control` and `tasks`.
pub const CONTROL_CAPABILITY: &str = "control";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    /// The first message of each side.
    Hello(Hello),
    /// Who is asking. `subject.roles` is always empty on the wire: the receiver resolves roles from the
    /// peer's certificate, and the rest of the subject is a claim to check against it.
    Asking { subject: Subject },
    /// One operation asked of a Node. Every field is required.
    Request {
        /// Chosen by the sender and never reused; the receiver refuses to run the same one twice.
        operation_id: String,
        /// Such as `logs.search`.
        operation: String,
        /// As in `Asking`.
        subject: Subject,
        /// The control plane leader's term; 0 without one. A Node refuses one lower than it has seen.
        epoch: u64,
        /// The desired state revision the request was made from; 0 without one.
        revision: u64,
    },
    /// Why the sender refuses, sent before it closes or instead of a result. Never answered with another.
    Refused {
        /// A `porthmos_error::Error` code. Only the code: the cause can repeat what the peer sent.
        code: String,
        /// The request refused, when it is one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        operation_id: Option<String>,
    },
    /// What a Node has announced since a cursor. It answers at once if it has something, else it may wait a
    /// while and answer with an empty batch.
    Events {
        /// As in `Asking`.
        subject: Subject,
        /// The `boot` of the batch that gave `after`. Both are left out the first time, to get what is kept.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        boot: Option<String>,
        /// The `next` of the last batch.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<u64>,
    },
    /// The answer to `events`.
    EventBatch {
        /// Changes each time the Node starts.
        boot: String,
        /// The cursor to ask with next.
        next: u64,
        /// Events after the cursor asked with may be missing, so re-read the current state.
        lost: bool,
        /// Oldest first, at most `MAX_EVENTS_PER_BATCH`.
        events: Vec<Event>,
    },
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub api_versions: RangeInclusive<u32>,
    /// Such as `porthmos-node 0.7.2`.
    pub product_version: String,
    /// Features are gated by these, not by versions. Unknown names are ignored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<String>,
}

impl Hello {
    pub fn new(product_version: impl Into<String>) -> Self {
        Self { api_versions: API_VERSIONS, product_version: product_version.into(), capabilities: Vec::new() }
    }
}

/// The highest version both sides speak. The error names the peer in `affects`.
pub fn negotiate(ours: &RangeInclusive<u32>, peer: &Hello) -> Result<u32, Error> {
    let theirs = &peer.api_versions;
    let highest = *ours.end().min(theirs.end());
    if highest >= *ours.start().max(theirs.start()) {
        return Ok(highest);
    }
    let (code, fix) = if theirs.end() < ours.start() {
        ("api.peer_too_old", "api.update_peer")
    } else {
        ("api.peer_too_new", "api.update_self")
    };
    Err(Error::new(code).affects(peer.product_version.clone()).fix(fix))
}

pub fn decode(bytes: &[u8]) -> Result<Message, Error> {
    if bytes.len() > MAX_MESSAGE_BYTES {
        return Err(Error::new("api.message_too_large"));
    }
    // Only the position: serde's own text can repeat what the peer sent.
    let message = serde_json::from_slice(bytes)
        .map_err(|error| invalid(format!("line {} column {}", error.line(), error.column())))?;
    check(&message)?;
    Ok(message)
}

pub fn encode(message: &Message) -> Result<Vec<u8>, Error> {
    check(message)?;
    serde_json::to_vec(message).map_err(invalid)
}

fn invalid(cause: impl std::fmt::Display) -> Error {
    Error::new("api.invalid_message").cause(cause)
}

fn check(message: &Message) -> Result<(), Error> {
    // Control characters would let an identity forge lines in a log.
    let text = |field: &str, value: &str| {
        if value.is_empty() || value.len() > MAX_TEXT_BYTES || value.chars().any(char::is_control) {
            return Err(invalid(format!("{field} is empty, too long or holds a control character")));
        }
        Ok(())
    };
    let subject_claim = |subject: &Subject| {
        if !subject.roles.is_empty() {
            return Err(invalid("a peer does not choose its roles"));
        }
        text("subject.id", &subject.id)?;
        let optional = [("subject.on_behalf_of", &subject.on_behalf_of), ("subject.device", &subject.device)];
        optional.into_iter().try_for_each(|(field, value)| value.as_deref().map_or(Ok(()), |value| text(field, value)))
    };
    let code_like = |field: &str, value: &str| {
        text(field, value)?;
        if !value.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._".contains(&byte)) {
            return Err(invalid(format!("{field} is not lower case, digits, `.` and `_`")));
        }
        Ok(())
    };
    match message {
        Message::Hello(hello) => {
            if *hello.api_versions.start() == 0 || hello.api_versions.is_empty() {
                return Err(invalid("api_versions is not a range of versions"));
            }
            if hello.capabilities.len() > MAX_CAPABILITIES {
                return Err(invalid("too many capabilities"));
            }
            text("product_version", &hello.product_version)?;
            hello.capabilities.iter().try_for_each(|capability| text("capability", capability))
        }
        Message::Asking { subject } => subject_claim(subject),
        Message::Request { operation_id, operation, subject, .. } => {
            text("operation_id", operation_id)?;
            text("operation", operation)?;
            subject_claim(subject)
        }
        Message::Refused { code, operation_id } => {
            code_like("code", code)?;
            operation_id.as_deref().map_or(Ok(()), |id| text("operation_id", id))
        }
        Message::Events { subject, boot, after } => {
            if boot.is_some() != after.is_some() {
                return Err(invalid("boot and after come together"));
            }
            boot.as_deref().map_or(Ok(()), |boot| text("boot", boot))?;
            subject_claim(subject)
        }
        Message::EventBatch { boot, next, events, .. } => {
            text("boot", boot)?;
            if events.len() > MAX_EVENTS_PER_BATCH {
                return Err(invalid("too many events"));
            }
            // A batch out of order or past its own cursor would make a client repeat or skip events.
            if !events.is_sorted_by(|a, b| a.seq < b.seq) || events.last().is_some_and(|last| last.seq > *next) {
                return Err(invalid("seq does not rise up to next"));
            }
            events.iter().try_for_each(|event| {
                text("source", &event.source)?;
                code_like("kind", &event.kind)?;
                if event.about.is_empty() { Ok(()) } else { text("about", &event.about) }
            })
        }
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

#[cfg(test)]
mod tests;
