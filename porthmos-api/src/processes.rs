//! The processes of a Node's server. Sent only to a Node that advertises `CAPABILITY`, after `hello`, one question
//! per connection. A set of its own, so that adding it breaks no match on `crate::Message`, and so that it can ask
//! more of the peer than `discovery` does: a command line can hold secrets.
//!
//! The answer is one or more `processes_page` messages of one reading, one after another, `more` set on all but
//! the last. A client that did not get the last one has no list.

use porthmos_error::Error;
use porthmos_ops::Subject;
use serde::{Deserialize, Serialize};

use crate::{MAX_MESSAGE_BYTES, code_like, discovery::MAX_NAME_BYTES, invalid, parse, subject_claim};

/// The capability a Node advertises when it answers `processes`.
pub const CAPABILITY: &str = "processes";
/// The most processes in one page, and in a whole answer.
pub const MAX_PROCESSES: usize = 500;
/// The longest command line.
pub const MAX_COMMAND_BYTES: usize = 2048;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    Processes {
        /// As in `Asking`.
        subject: Subject,
    },
    /// Part of the answer to `processes`.
    ProcessesPage {
        /// When the processes were read, in milliseconds since the Unix epoch; the same on every page.
        at: u64,
        /// The user id the Node sees the peer as.
        uid: u32,
        processes: Vec<Process>,
        /// Another page follows.
        #[serde(default)]
        more: bool,
        /// Some of the processes that should be listed are missing.
        #[serde(default)]
        truncated: bool,
        /// Why there is no list, as a code such as `processes.unavailable`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        problem: Option<String>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Process {
    pub pid: u32,
    /// `u32::MAX` when it could not be read.
    pub uid: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    pub name: String,
    pub command: String,
    /// Of one CPU, since the reading before, so the first one has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_percent: Option<f32>,
    pub memory_percent: f32,
    pub nice: i32,
    /// Something was removed from `name` or `command`, so the server itself shows more.
    #[serde(default)]
    pub redacted: bool,
}

pub fn decode(bytes: &[u8]) -> Result<Message, Error> {
    let message = parse(bytes)?;
    check(&message)?;
    Ok(message)
}

pub fn encode(message: &Message) -> Result<Vec<u8>, Error> {
    check(message)?;
    let bytes = serde_json::to_vec(message).map_err(invalid)?;
    if bytes.len() > MAX_MESSAGE_BYTES {
        return Err(Error::new("api.message_too_large"));
    }
    Ok(bytes)
}

// Written by whoever started the process and shown by a client.
fn plain(field: &str, value: &str, max: usize) -> Result<(), Error> {
    if value.len() > max || value.chars().any(char::is_control) {
        return Err(invalid(format!("{field} is too long or holds a control character")));
    }
    Ok(())
}

fn check(message: &Message) -> Result<(), Error> {
    match message {
        Message::Processes { subject } => subject_claim(subject),
        Message::ProcessesPage { processes, problem, .. } => {
            if processes.len() > MAX_PROCESSES {
                return Err(invalid("too many processes"));
            }
            problem.as_deref().map_or(Ok(()), |code| code_like("problem", code))?;
            processes.iter().try_for_each(|process| {
                plain("name", &process.name, MAX_NAME_BYTES)?;
                plain("user", process.user.as_deref().unwrap_or_default(), MAX_NAME_BYTES)?;
                plain("command", &process.command, MAX_COMMAND_BYTES)
            })
        }
    }
}
