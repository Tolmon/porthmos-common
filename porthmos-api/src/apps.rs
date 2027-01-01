//! The apps a Node deploys and the plans waiting for them, read only. Sent only to a Node that advertises
//! `CAPABILITY`, after `hello`, one question and one answer per connection.
//! A set of its own, like `crate::control`.
//!
//! Of an app's environment only the names are ever sent.

use porthmos_error::Error;
use porthmos_ops::Subject;
use serde::{Deserialize, Serialize};

use crate::{invalid, parse, subject_claim, text};

/// The capability a Node advertises when it answers `apps`.
pub const CAPABILITY: &str = "apps";
/// The most entries in one page. The sender also keeps a page under `MAX_MESSAGE_BYTES`.
pub const MAX_PER_PAGE: usize = 64;
/// The most ports of one app.
pub const MAX_PORTS: usize = 16;
/// The most environment names of one app.
pub const MAX_ENV: usize = 64;
/// The most `not_applied` of one project.
pub const MAX_NOT_APPLIED: usize = 65;
/// The longest image reference or image digest; every other text is at most `MAX_TEXT_BYTES`.
pub const MAX_IMAGE_BYTES: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    Apps {
        /// As in `Asking`.
        subject: Subject,
        /// The `next` of the last page; left out for the first.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<Key>,
    },
    /// The answer to `apps`.
    AppsPage {
        /// By project, each project's own entry before its apps by name; at most `MAX_PER_PAGE`.
        entries: Vec<Entry>,
        /// Set when there is more.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next: Option<Key>,
    },
}

/// Where an entry stands in the order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    pub project: String,
    /// Left out for the project's own entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "entry", rename_all = "snake_case")]
pub enum Entry {
    Project(Project),
    App(App),
}

/// A project whose manifest repository the Node follows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub project: String,
    /// The environment this server applies.
    pub environment: String,
    /// The id of the plan that waits for approval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// Why no plan can be offered: a code, which may be followed by a space and what it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// How the last approved plan stands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved: Option<Stage>,
    /// Why it failed, as `error`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_error: Option<String>,
    /// What the pending plan leaves out, such as `app/web secret files`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_applied: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Applying,
    Applied,
    Failed,
}

/// One app: as approved, as the pending plan would have it, or both.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    pub project: String,
    pub name: String,
    /// Left out for an app that is only in the pending plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<State>,
    /// Why it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Docker's word for it when the Node last looked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<String>,
    /// The digest of the image it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    /// As approved; left out when `state` is, and when it is `removing`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec: Option<Spec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<Pending>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Pending,
    Pulling,
    Applied,
    Failed,
    /// Approved to be taken away, and not yet.
    Removing,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spec {
    pub image: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ports: Vec<Port>,
    /// Names only, never values.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Port {
    /// On the server's loopback address.
    pub host: u16,
    /// The one the app listens on.
    pub container: u16,
}

/// What the pending plan does to an app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    pub change: Change,
    /// As it will be; left out when `change` is `removed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec: Option<Spec>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Added,
    Changed,
    Removed,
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
        Message::Apps { subject, after } => {
            after.as_ref().map_or(Ok(()), check_key)?;
            subject_claim(subject)
        }
        Message::AppsPage { entries, next } => {
            if entries.len() > MAX_PER_PAGE {
                return Err(invalid("too many entries"));
            }
            next.as_ref().map_or(Ok(()), check_key)?;
            entries.iter().try_for_each(check_entry)
        }
    }
}

fn check_key(key: &Key) -> Result<(), Error> {
    text("key.project", &key.project)?;
    optional("key.app", &key.app)
}

fn optional(field: &str, value: &Option<String>) -> Result<(), Error> {
    value.as_deref().map_or(Ok(()), |value| text(field, value))
}

fn long(field: &str, value: &str) -> Result<(), Error> {
    if value.is_empty() || value.len() > MAX_IMAGE_BYTES || value.chars().any(char::is_control) {
        return Err(invalid(format!("{field} is empty, too long or holds a control character")));
    }
    Ok(())
}

fn check_entry(entry: &Entry) -> Result<(), Error> {
    match entry {
        Entry::Project(one) => {
            text("project", &one.project)?;
            text("environment", &one.environment)?;
            optional("plan", &one.plan)?;
            optional("error", &one.error)?;
            optional("approved_error", &one.approved_error)?;
            if one.not_applied.len() > MAX_NOT_APPLIED {
                return Err(invalid("too many not_applied"));
            }
            one.not_applied.iter().try_for_each(|one| text("not_applied", one))
        }
        Entry::App(app) => {
            text("project", &app.project)?;
            text("name", &app.name)?;
            optional("code", &app.code)?;
            optional("running", &app.running)?;
            app.digest.as_deref().map_or(Ok(()), |digest| long("digest", digest))?;
            let pending = app.pending.as_ref().and_then(|pending| pending.spec.as_ref());
            app.spec.iter().chain(pending).try_for_each(check_spec)
        }
    }
}

fn check_spec(spec: &Spec) -> Result<(), Error> {
    long("image", &spec.image)?;
    if spec.ports.len() > MAX_PORTS || spec.env.len() > MAX_ENV {
        return Err(invalid("too many ports or environment names"));
    }
    spec.env.iter().try_for_each(|name| text("env", name))
}

#[cfg(test)]
mod tests {
    use porthmos_ops::SubjectKind;

    use super::*;

    #[test]
    fn the_messages_are_as_clients_read_them_and_are_bounded() {
        let line = br#"{"type":"apps","subject":{"kind":"user","id":"ann"}}"#;
        let asked = Message::Apps { subject: Subject::new(SubjectKind::User, "ann"), after: None };
        assert_eq!(decode(line).unwrap(), asked);

        let answer = br#"{"type":"apps_page","entries":[{"entry":"project","project":"shop","environment":"prod","plan":"3f9a"},{"entry":"app","project":"shop","name":"web","state":"failed","code":"deploy.start_failed","spec":{"image":"nginx:1","ports":[{"host":8080,"container":80}],"env":["TOKEN"]},"pending":{"change":"removed"}}],"next":{"project":"shop","app":"web"}}"#;
        let page = decode(answer).unwrap();
        assert_eq!(encode(&page).unwrap(), answer);

        let app = |spec| Entry::App(App { project: "shop".into(), name: "web".into(), spec, ..App::default() });
        let spec = Spec { image: "nginx".into(), ..Spec::default() };
        let bad = [
            vec![app(Some(Spec { image: "a".repeat(MAX_IMAGE_BYTES + 1), ..spec.clone() }))],
            vec![app(Some(Spec { env: vec!["A".into(); MAX_ENV + 1], ..spec.clone() }))],
            vec![app(Some(Spec { env: vec!["a\nb".into()], ..spec }))],
            vec![app(None); MAX_PER_PAGE + 1],
        ];
        for entries in bad {
            assert!(encode(&Message::AppsPage { entries, next: None }).is_err());
        }
    }
}
