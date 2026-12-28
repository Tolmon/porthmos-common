use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::log::MAX_LINE_BYTES;

/// The format new records are written in. Format 1 (porthmos-audit 0.4) is still read and verified.
pub const FORMAT_VERSION: u32 = 2;
/// The most characters in the action, the agent role and each string or key of a payload.
pub const MAX_TEXT_CHARS: usize = 500;
/// The `prev` of the first record of a chain.
pub const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

// Well under the 128 levels at which serde_json stops parsing, so what is written can be read.
const MAX_PAYLOAD_DEPTH: usize = 32;

/// Who did it. Written as `user`, `system` or `agent:<role>`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Actor {
    /// The person using the program.
    User,
    /// The program itself. The log's own markers use it, with the actions `rotate` and `chain_break`.
    System,
    /// An automated agent, with its non-empty role.
    Agent(String),
}

impl Actor {
    fn text(&self) -> String {
        match self {
            Actor::User => "user".to_string(),
            Actor::System => "system".to_string(),
            Actor::Agent(role) => format!("agent:{role}"),
        }
    }

    fn parse(text: &str) -> Option<Actor> {
        match text {
            "user" => Some(Actor::User),
            "system" => Some(Actor::System),
            other => {
                other.strip_prefix("agent:").filter(|role| !role.is_empty()).map(|role| Actor::Agent(role.to_string()))
            }
        }
    }
}

impl Serialize for Actor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text())
    }
}

impl<'de> Deserialize<'de> for Actor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Actor, D::Error> {
        let text = String::deserialize(deserializer)?;
        Actor::parse(&text).ok_or_else(|| serde::de::Error::custom("unknown actor"))
    }
}

/// How it went, or how far it has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Outcome {
    /// Done.
    Ok,
    /// Tried and failed.
    Failed,
    /// Refused by a rule.
    Denied,
    /// Stopped before it finished.
    Cancelled,
    /// Allowed by a person, not yet done.
    Approved,
    /// Refused by a person.
    Declined,
    /// Asked for, not yet decided.
    Requested,
}

/// What the caller wants recorded. The log adds the time, the sequence number and the chain.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Entry {
    /// Who did it.
    pub actor: Actor,
    /// What was done, such as `delete_file`.
    pub action: String,
    /// How it went.
    pub outcome: Outcome,
    /// Anything else, or `Value::Null` for nothing. Numbers must be integers.
    pub payload: Value,
}

impl Entry {
    /// An entry without a payload.
    pub fn new(actor: Actor, action: impl Into<String>, outcome: Outcome) -> Entry {
        Entry { actor, action: action.into(), outcome, payload: Value::Null }
    }

    /// Replaces the payload.
    pub fn with_payload(mut self, payload: Value) -> Entry {
        self.payload = payload;
        self
    }
}

mod seconds {
    use chrono::{DateTime, SecondsFormat, Utc};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(time: &DateTime<Utc>, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&time.to_rfc3339_opts(SecondsFormat::Secs, true))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<DateTime<Utc>, D::Error> {
        let text = String::deserialize(deserializer)?;
        DateTime::parse_from_rfc3339(&text).map(|time| time.with_timezone(&Utc)).map_err(serde::de::Error::custom)
    }
}

/// One line of the log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "Line", try_from = "Line")]
#[non_exhaustive]
pub struct Record {
    /// The format of the line: 1 or 2.
    pub v: u32,
    /// Position in the chain, counting across rotated files.
    pub seq: u64,
    /// When it was appended, to the second.
    pub time: DateTime<Utc>,
    /// Who did it.
    pub actor: Actor,
    /// What was done.
    pub action: String,
    /// How it went.
    pub outcome: Outcome,
    /// The caller's data, or `Value::Null`. In a format 1 record it is an object with the keys `connection`,
    /// `environment`, `summary`, `duration_ms`, `output_bytes` and `redactions`.
    pub payload: Value,
    /// The hash of the record before, or [`GENESIS`].
    pub prev: String,
    /// SHA-256 over `prev` and the rest of the line.
    pub hash: String,
}

// Both layouts on disk. The field order is the written order, and format 1 must not move.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    v: u32,
    seq: u64,
    #[serde(with = "seconds")]
    time: DateTime<Utc>,
    actor: Actor,
    action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    connection: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    environment: Option<String>,
    outcome: Outcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    redactions: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    payload: Option<Value>,
    prev: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    hash: Option<String>,
}

impl From<Record> for Line {
    fn from(record: Record) -> Line {
        let old = record.v == 1;
        let text = |key: &str| old.then(|| record.payload[key].as_str().unwrap_or_default().to_string());
        let number = |key: &str| old.then(|| record.payload[key].as_u64().unwrap_or_default());
        Line {
            connection: text("connection"),
            environment: text("environment"),
            summary: text("summary"),
            duration_ms: number("duration_ms"),
            output_bytes: number("output_bytes"),
            redactions: number("redactions").map(|count| u32::try_from(count).unwrap_or(u32::MAX)),
            payload: (!old && !record.payload.is_null()).then_some(record.payload),
            v: record.v,
            seq: record.seq,
            time: record.time,
            actor: record.actor,
            action: record.action,
            outcome: record.outcome,
            prev: record.prev,
            hash: Some(record.hash),
        }
    }
}

impl TryFrom<Line> for Record {
    type Error = &'static str;

    fn try_from(line: Line) -> Result<Record, &'static str> {
        let payload = match (
            line.v,
            line.connection,
            line.environment,
            line.summary,
            line.duration_ms,
            line.output_bytes,
            line.redactions,
            line.payload,
        ) {
            (1, Some(connection), Some(environment), Some(summary), Some(duration), Some(bytes), Some(count), None) => {
                serde_json::json!({
                    "connection": connection,
                    "environment": environment,
                    "summary": summary,
                    "duration_ms": duration,
                    "output_bytes": bytes,
                    "redactions": count,
                })
            }
            (FORMAT_VERSION, None, None, None, None, None, None, payload) => payload.unwrap_or_default(),
            _ => return Err("not a known record layout"),
        };
        Ok(Record {
            v: line.v,
            seq: line.seq,
            time: line.time,
            actor: line.actor,
            action: line.action,
            outcome: line.outcome,
            payload,
            prev: line.prev,
            hash: line.hash.ok_or("the record has no hash")?,
        })
    }
}

/// Why an entry was refused. Nothing is written for a refused entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EntryError {
    /// A text is over [`MAX_TEXT_CHARS`].
    TextTooLong,
    /// A text has a control character.
    ControlCharacter,
    /// An agent has no role.
    EmptyRole,
    /// The payload has a number that is not an integer; it might not read back exactly.
    Fraction,
    /// The payload is nested too deeply.
    TooDeep,
    /// The whole line would be over 64 KiB.
    TooLarge,
}

impl std::fmt::Display for EntryError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            EntryError::TextTooLong => "a text in the audit entry is too long",
            EntryError::ControlCharacter => "a text in the audit entry has a control character",
            EntryError::EmptyRole => "the agent in the audit entry has no role",
            EntryError::Fraction => "the audit payload has a number that is not an integer",
            EntryError::TooDeep => "the audit payload is nested too deeply",
            EntryError::TooLarge => "the audit entry is too large",
        })
    }
}

impl std::error::Error for EntryError {}

fn check_text(text: &str) -> Result<(), EntryError> {
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(EntryError::TextTooLong);
    }
    if text.chars().any(char::is_control) {
        return Err(EntryError::ControlCharacter);
    }
    Ok(())
}

// Checks the payload and sorts its keys, so a line reads back the same whether or not some other crate in the
// build turns on serde_json's `preserve_order`.
fn checked(payload: Value, depth: usize) -> Result<Value, EntryError> {
    if depth > MAX_PAYLOAD_DEPTH {
        return Err(EntryError::TooDeep);
    }
    Ok(match payload {
        Value::String(text) => {
            check_text(&text)?;
            Value::String(text)
        }
        Value::Number(number) if !number.is_i64() && !number.is_u64() => return Err(EntryError::Fraction),
        Value::Array(items) => {
            Value::Array(items.into_iter().map(|item| checked(item, depth + 1)).collect::<Result<_, _>>()?)
        }
        Value::Object(map) => {
            let mut pairs: Vec<(String, Value)> = map.into_iter().collect();
            pairs.sort_by(|left, right| left.0.cmp(&right.0));
            let mut sorted = Map::new();
            for (key, value) in pairs {
                check_text(&key)?;
                sorted.insert(key, checked(value, depth + 1)?);
            }
            Value::Object(sorted)
        }
        other => other,
    })
}

/// The hash `record` should carry.
pub fn record_hash(record: &Record) -> String {
    let mut body = Line::from(record.clone());
    body.hash = None;
    let text = serde_json::to_string(&body).unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(record.prev.as_bytes());
    hasher.update(text.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Checks `entry` and turns it into the record that follows `prev`. [`AuditLog`](crate::AuditLog) does this
/// for you.
pub fn seal(entry: Entry, seq: u64, time: DateTime<Utc>, prev: &str) -> Result<Record, EntryError> {
    check_text(&entry.action)?;
    if let Actor::Agent(role) = &entry.actor {
        if role.is_empty() {
            return Err(EntryError::EmptyRole);
        }
        check_text(role)?;
    }
    let time = DateTime::from_timestamp(time.timestamp(), 0).unwrap_or(time);
    let mut record = Record {
        v: FORMAT_VERSION,
        seq,
        time,
        actor: entry.actor,
        action: entry.action,
        outcome: entry.outcome,
        payload: checked(entry.payload, 0)?,
        prev: prev.to_string(),
        hash: String::new(),
    };
    record.hash = record_hash(&record);
    if record.to_line().len() > MAX_LINE_BYTES {
        return Err(EntryError::TooLarge);
    }
    Ok(record)
}

impl Record {
    /// The line as written, without the newline.
    pub fn to_line(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
