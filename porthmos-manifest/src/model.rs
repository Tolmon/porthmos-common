use std::{collections::BTreeMap, num::NonZeroU16};

use porthmos_ops::{Decision, Mode, Operation, Policy as ToolPolicy, Tier, stricter};
use serde::Deserialize;

/// A validated manifest repository: one project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    /// The project name.
    pub name: String,
    /// Logical host names. How to reach one is in each user's own profile, never in git.
    pub hosts: Vec<String>,
    /// The declared environments by name.
    pub environments: BTreeMap<String, Environment>,
}

impl Manifest {
    /// Decides `operation` on an environment, or `None` if it is not declared. `mode` is the effective one
    /// ([`porthmos_ops::Grants::effective`]); the environment only ever makes it stricter. Production always
    /// needs consent, whatever `apply` says, and no environment lowers the tier the operation arrives with.
    pub fn decide(
        &self, environment: &str, policy: &ToolPolicy, mut operation: Operation, mode: Option<Mode>,
    ) -> Option<Decision> {
        let apply = match self.environments.get(environment)?.apply {
            Apply::Ask => Mode::Ask,
            Apply::Auto => Mode::Allow,
        };
        if is_production(environment) {
            operation.tier = Some(Tier::Prod);
        }
        Some(policy.decide(&operation, mode.map(|mode| stricter(mode, apply))))
    }
}

pub(crate) fn is_production(environment: &str) -> bool {
    matches!(environment, "prod" | "production")
}

/// One environment: its policy from `project.toml` and its contents from `env/<name>.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Environment {
    /// Whether a change is applied without asking.
    pub apply: Apply,
    /// What happens when a host no longer matches the manifest.
    pub drift: Drift,
    /// Blueprints applied, by name.
    pub blueprints: BTreeMap<String, Blueprint>,
    /// Apps, by name.
    pub apps: BTreeMap<String, App>,
    /// Routes, by public host name.
    pub routes: BTreeMap<String, Route>,
}

/// The apply policy. `ask` unless written out; production may not use `auto`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Apply {
    /// A person approves the plan.
    #[default]
    Ask,
    /// The plan is applied as it arrives.
    Auto,
}

/// The drift policy. `report` unless written out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Drift {
    /// Drift is shown.
    #[default]
    Report,
    /// Drift is undone.
    Correct,
}

/// A blueprint applied to hosts.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blueprint {
    /// Hosts it applies to.
    pub hosts: Vec<String>,
    /// `builtin:<name>`, or `blueprints/<name>.toml` in this repository.
    pub source: String,
    /// The blueprint version.
    pub version: u32,
}

/// An app.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    /// The image to run; empty when `build` is written, which is then all that is.
    #[serde(default)]
    pub image: String,
    /// What the server builds the image from.
    #[serde(default)]
    pub build: Option<Build>,
    /// Hosts it runs on.
    pub hosts: Vec<String>,
    /// Ports it takes on each of those hosts.
    #[serde(default)]
    pub ports: Vec<Port>,
    /// Environment variables.
    #[serde(default)]
    pub env: BTreeMap<String, EnvValue>,
    /// Secrets delivered as files, by file name. Every value is a secret reference.
    #[serde(default)]
    pub files: BTreeMap<String, String>,
}

/// A Dockerfile in a public Git repository, at one commit. It pins the source, not the image: what the Dockerfile
/// fetches is whatever is there on the day.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    /// `https://host/path.git`
    pub git: String,
    /// The full commit hash; a branch or a tag can move.
    pub commit: String,
    /// The folder that holds the `Dockerfile`, if not the repository's own.
    #[serde(default)]
    pub folder: Option<String>,
}

/// A port of an app: `8080`, or `"8080:80"` when the app listens on another number than the host's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "WrittenPort")]
pub struct Port {
    /// The port taken on the host, which a route names.
    pub host: NonZeroU16,
    /// The port the app listens on.
    pub container: NonZeroU16,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WrittenPort {
    One(NonZeroU16),
    Pair(String),
}

impl TryFrom<WrittenPort> for Port {
    type Error = &'static str;

    fn try_from(written: WrittenPort) -> Result<Self, Self::Error> {
        let number = |text: &str| {
            let digits = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
            text.parse::<NonZeroU16>().ok().filter(|_| digits)
        };
        match written {
            WrittenPort::One(port) => Some(Port { host: port, container: port }),
            WrittenPort::Pair(text) => text
                .split_once(':')
                .and_then(|(host, container)| Some(Port { host: number(host)?, container: number(container)? })),
        }
        .ok_or("a port is a number or \"host:container\"")
    }
}

/// The value of an environment variable.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum EnvValue {
    /// Text, or a secret reference (see [`SecretRef::parse`]).
    Text(String),
    /// `{ plain = "..." }`: the writer says a secret-looking name holds no secret.
    Plain(Plain),
}

/// The explicit "this is not a secret" form.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plain {
    /// The value.
    pub plain: String,
}

/// A route from a public host name to an app of the same environment.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    /// The app.
    pub app: String,
    /// The app's port.
    pub port: NonZeroU16,
    /// TLS handling.
    #[serde(default)]
    pub tls: Tls,
}

/// TLS handling of a route.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tls {
    /// A certificate is obtained and renewed.
    #[default]
    Auto,
    /// No TLS.
    Off,
}

/// The parts of `secret://<project>/<environment>/<name>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecretRef<'a> {
    /// The project.
    pub project: &'a str,
    /// The environment.
    pub environment: &'a str,
    /// The secret's name.
    pub name: &'a str,
}

impl<'a> SecretRef<'a> {
    /// Parses a whole string. A reference inside a longer value is not a reference.
    pub fn parse(text: &'a str) -> Option<SecretRef<'a>> {
        let mut parts = text.strip_prefix("secret://")?.split('/');
        let reference = SecretRef { project: parts.next()?, environment: parts.next()?, name: parts.next()? };
        let valid = [reference.project, reference.environment, reference.name].into_iter().all(is_name);
        (valid && parts.next().is_none()).then_some(reference)
    }
}

// Project, environment, host, app, blueprint, file and secret names. Safe as a path segment.
pub(crate) fn is_name(text: &str) -> bool {
    (1..=63).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Project {
    #[allow(dead_code)] // read before the schema is applied
    pub format: i64,
    pub name: String,
    #[serde(default)]
    pub hosts: Vec<String>,
    #[serde(default)]
    pub environments: BTreeMap<String, Policy>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Policy {
    #[serde(default)]
    pub apply: Apply,
    #[serde(default)]
    pub drift: Drift,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EnvFile {
    #[serde(default)]
    pub blueprints: BTreeMap<String, Blueprint>,
    #[serde(default)]
    pub apps: BTreeMap<String, App>,
    #[serde(default)]
    pub routes: BTreeMap<String, Route>,
}
