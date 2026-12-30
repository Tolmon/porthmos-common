//! Searching the logs a Node's server has: its journal, the files its owner listed and its containers. Sent
//! only to a Node that advertises `CAPABILITY`, after `hello`, one question and one answer per connection.
//! A set of its own, so that adding it breaks no match on `crate::Message`.
//!
//! A log line is written by whoever can write to that log, so it is hostile data: `decode` refuses control
//! characters, and a client still must not take a line for anything but text to show.

use porthmos_error::Error;
use porthmos_ops::Subject;
use serde::{Deserialize, Serialize};

use crate::{MAX_MESSAGE_BYTES, code_like, invalid, parse, subject_claim, text};

/// The capability a Node advertises when it answers `logs`.
pub const CAPABILITY: &str = "logs";
/// The longest text searched for.
pub const MAX_CONTAINS_BYTES: usize = 256;
/// The most lines in one page.
pub const MAX_LINES: usize = 500;
/// The longest line; a longer one is cut.
pub const MAX_LINE_BYTES: usize = 2048;
/// The longest encoded page, leaving room in a message for its frame.
pub const MAX_PAGE_BYTES: usize = MAX_MESSAGE_BYTES - 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    /// Searches one source, newest first.
    Logs {
        /// As in `Asking`.
        subject: Subject,
        source: Source,
        /// The oldest and the newest time wanted, in milliseconds since the Unix epoch, both included.
        from: u64,
        to: u64,
        /// Plain text a line must contain, case and all; empty for every line. It is looked for in the line as
        /// it is sent, with its secrets already removed.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        contains: String,
        /// The `next` of the last page, with the rest of the question unchanged; left out for the first.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cursor: Option<String>,
    },
    /// The answer to `logs`.
    LogsPage {
        /// Newest first, at most `MAX_LINES`.
        lines: Vec<Line>,
        /// Set when there may be more. A page can be empty and have it: the search stopped before it found any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next: Option<String>,
        /// Why there is no answer, as a code such as `logs.unknown_source`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        problem: Option<String>,
    },
}

/// Where to search.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Source {
    Journal,
    /// A file the server's owner listed, by the name of its entry.
    File {
        name: String,
    },
    /// A Docker container, by its name.
    Container {
        name: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// In milliseconds since the Unix epoch. A line of a file has it only if it starts with a time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
    /// What wrote it, as the journal names it; empty for other sources.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub origin: String,
    pub text: String,
}

/// Whether `name` can be a Docker container's: it starts with a letter or digit, holds only those, `_`, `.`
/// and `-`, and is at most 128 bytes.
pub fn container_name(name: &str) -> bool {
    let rest = |byte: u8| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte);
    name.len() <= 128 && name.starts_with(|c: char| c.is_ascii_alphanumeric()) && name.bytes().all(rest)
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

/// No control characters but the tab, so that a line cannot drive the terminal that shows it.
fn plain(field: &str, value: &str, max: usize) -> Result<(), Error> {
    if value.len() > max || value.chars().any(|c| c.is_control() && c != '\t') {
        return Err(invalid(format!("{field} is too long or holds a control character")));
    }
    Ok(())
}

fn check(message: &Message) -> Result<(), Error> {
    match message {
        Message::Logs { subject, source, from, to, contains, cursor } => {
            match source {
                Source::Journal => {}
                Source::File { name } => text("source.name", name)?,
                Source::Container { name } => {
                    if !container_name(name) {
                        return Err(invalid("source.name is not a container's"));
                    }
                }
            }
            if from > to {
                return Err(invalid("from is after to"));
            }
            plain("contains", contains, MAX_CONTAINS_BYTES)?;
            cursor.as_deref().map_or(Ok(()), |cursor| plain("cursor", cursor, MAX_LINE_BYTES))?;
            subject_claim(subject)
        }
        Message::LogsPage { lines, next, problem } => {
            if lines.len() > MAX_LINES {
                return Err(invalid("too many lines"));
            }
            next.as_deref().map_or(Ok(()), |next| plain("next", next, MAX_LINE_BYTES))?;
            problem.as_deref().map_or(Ok(()), |code| code_like("problem", code))?;
            lines.iter().try_for_each(|line| {
                plain("origin", &line.origin, crate::MAX_TEXT_BYTES)?;
                plain("text", &line.text, MAX_LINE_BYTES)
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use porthmos_ops::{Subject, SubjectKind};

    use super::*;

    fn asked(source: Source, contains: &str) -> Message {
        let subject = Subject::new(SubjectKind::User, "ann");
        Message::Logs { subject, source, from: 1, to: 2, contains: contains.into(), cursor: None }
    }

    fn page(text: &str, count: usize) -> Message {
        let line = Line { at: Some(1), origin: "ssh.service".into(), text: text.into() };
        Message::LogsPage { lines: vec![line; count], next: Some("s=1;i=2".into()), problem: None }
    }

    #[test]
    fn a_question_and_a_page_come_back_as_they_were_sent() {
        let file = Source::File { name: "nginx errors".into() };
        let container = Source::Container { name: "web-1".into() };
        for message in [asked(Source::Journal, ""), asked(file, "a\tb"), asked(container, "x"), page("a\tb", 1)] {
            assert_eq!(decode(&encode(&message).unwrap()).unwrap(), message);
        }
    }

    #[test]
    fn what_could_forge_or_flood_is_refused() {
        let container = |name: &str| asked(Source::Container { name: name.into() }, "");
        let long = "x".repeat(MAX_LINE_BYTES + 1);
        for bad in [
            container(""),
            container(".."),
            container("-a"),
            container("a/b"),
            container("a?tail=all"),
            container("a b"),
            container(&"a".repeat(129)),
            asked(Source::Journal, "a\nb"),
            asked(Source::Journal, &"x".repeat(MAX_CONTAINS_BYTES + 1)),
            page("\u{1b}[2J", 1),
            page("a\u{9b}", 1),
            page(&long, 1),
            page("x", MAX_LINES + 1),
        ] {
            assert!(encode(&bad).is_err(), "{bad:?}");
        }
    }
}
