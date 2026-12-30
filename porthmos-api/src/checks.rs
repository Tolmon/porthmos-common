//! How a Node's HTTP, TCP and certificate checks stand. Sent only to a Node that advertises `CAPABILITY`, after
//! `hello`, one question and one answer per connection. A set of its own, so that adding it breaks no match on
//! `crate::Message`.

use porthmos_error::Error;
use porthmos_ops::Subject;
use serde::{Deserialize, Serialize};

use crate::{MAX_MESSAGE_BYTES, invalid, parse, subject_claim, text};

/// The capability a Node advertises when it answers `checks`.
pub const CAPABILITY: &str = "checks";
/// The most checks on one server.
pub const MAX_CHECKS: usize = 100;
/// The longest encoded report, leaving room in a message for its frame.
pub const MAX_REPORT_BYTES: usize = MAX_MESSAGE_BYTES - 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    Checks {
        /// As in `Asking`.
        subject: Subject,
    },
    /// The answer to `checks`.
    ChecksReport {
        /// Left out when the Node has none, as just after a start.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        report: Option<Report>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    /// By name, at most `MAX_CHECKS`.
    pub checks: Vec<Check>,
    /// Some did not fit.
    #[serde(default)]
    pub truncated: bool,
}

/// One check. What it connects to is not sent: an address can be a credential.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub name: String,
    /// What it is told of as: its group, or else its name.
    pub group: String,
    pub state: State,
    /// Why its last try missed, in words; left out after a success. It can be set while `state` is still
    /// `passing`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// When `state` last changed, in milliseconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    /// It tells nothing until then, in milliseconds since the Unix epoch. May be past.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silenced_until: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Not tried often enough to say.
    #[default]
    Unknown,
    Passing,
    Failing,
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

/// A report as a module hands it to the Node, which checks it like a peer's.
pub fn decode_report(bytes: &[u8]) -> Result<Report, Error> {
    if bytes.len() > MAX_REPORT_BYTES {
        return Err(Error::new("api.message_too_large"));
    }
    let report = parse(bytes)?;
    check_report(&report)?;
    Ok(report)
}

fn check(message: &Message) -> Result<(), Error> {
    match message {
        Message::Checks { subject } => subject_claim(subject),
        Message::ChecksReport { report } => report.as_ref().map_or(Ok(()), check_report),
    }
}

fn check_report(report: &Report) -> Result<(), Error> {
    if report.checks.len() > MAX_CHECKS {
        return Err(invalid("too many checks"));
    }
    report.checks.iter().try_for_each(|check| {
        text("name", &check.name)?;
        text("group", &check.group)?;
        check.why.as_deref().map_or(Ok(()), |why| text("why", why))
    })
}

#[cfg(test)]
mod tests {
    use porthmos_ops::{Subject, SubjectKind};

    use super::*;

    fn one(name: &str) -> Check {
        Check {
            name: name.into(),
            group: "shop".into(),
            state: State::Failing,
            why: Some("HTTP status 500".into()),
            since: Some(1),
            silenced_until: None,
        }
    }

    #[test]
    fn a_report_comes_back_as_it_was_sent_and_is_bounded() {
        let report = Report { checks: vec![one("web")], truncated: false };
        for message in [
            Message::Checks { subject: Subject::new(SubjectKind::User, "ann") },
            Message::ChecksReport { report: Some(report.clone()) },
        ] {
            assert_eq!(decode(&encode(&message).unwrap()).unwrap(), message);
        }
        assert_eq!(decode_report(&serde_json::to_vec(&report).unwrap()).unwrap(), report);
        for bad in [vec![one("a\nb")], vec![one("web"); MAX_CHECKS + 1]] {
            let bad = Message::ChecksReport { report: Some(Report { checks: bad, truncated: false }) };
            assert!(encode(&bad).is_err());
        }
    }
}
