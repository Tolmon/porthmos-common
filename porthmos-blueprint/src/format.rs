//! The file format and its validation.

use std::collections::BTreeSet;

use porthmos_error::Error;
use porthmos_manifest::credential_lines;
use serde::Deserialize;

use crate::text::INVISIBLE;

/// The newest blueprint format this version reads.
pub const FORMAT: i64 = 1;
/// The largest blueprint text.
pub const MAX_BYTES: usize = 256 * 1024;
/// The most steps in one blueprint.
pub const MAX_STEPS: usize = 200;
/// The longest command.
pub const MAX_COMMAND_BYTES: usize = 8 * 1024;
const MAX_TITLE_CHARS: usize = 200;

/// A validated blueprint. [`Blueprint::parse`] is the only way to make one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blueprint {
    name: String,
    version: u32,
    steps: Vec<Step>,
}

/// One step. The commands are lines for `sh` on the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// Unique in the blueprint.
    pub id: String,
    /// What a person reads in the plan.
    pub title: String,
    /// Whether every command of the step needs root.
    pub root: bool,
    /// Exits 0 when there is nothing to do. It must change nothing.
    pub check: String,
    /// Makes the change.
    pub action: String,
    /// Exits 0 when the change works.
    pub verify: String,
    /// Undoes the action; `None` when the step says it cannot be undone.
    pub reverse: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: i64,
    name: String,
    version: u32,
    steps: Vec<FileStep>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileStep {
    id: String,
    title: String,
    #[serde(default)]
    root: bool,
    check: String,
    action: String,
    verify: String,
    reverse: Reverse,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Reverse {
    Command(String),
    // Only `false`: "cannot be undone" has to be written out.
    Never(bool),
}

impl Blueprint {
    /// Reads one blueprint. Stops at the first problem.
    pub fn parse(text: &str) -> Result<Blueprint, Error> {
        if text.len() > MAX_BYTES {
            return Err(invalid("blueprint.too_large", "file", "larger than 256 KiB"));
        }
        // The parser's messages quote the file, so only the line is kept.
        let line = |span: Option<std::ops::Range<usize>>| {
            let start = span.map_or(0, |span| span.start).min(text.len());
            format!("line {}", text.as_bytes()[..start].iter().filter(|byte| **byte == b'\n').count() + 1)
        };
        let document = toml_edit::Document::parse(text)
            .map_err(|problem| invalid("blueprint.syntax", line(problem.span()), "not valid TOML"))?;
        // The scan the manifest loader runs: keys, comments and decoded values.
        if let Some(line) = credential_lines(text, &document).first() {
            return Err(invalid("blueprint.plaintext_secret", format!("line {line}"), "looks like a credential"));
        }
        // Checked first: a newer format would otherwise show up as unknown keys.
        if document.get("format").and_then(|item| item.as_integer()).is_some_and(|format| format > FORMAT) {
            return Err(invalid("blueprint.format_newer", "format", "newer than this version reads; update Porthmos"));
        }
        let file: File = toml_edit::de::from_str(text).map_err(|problem| {
            let cause = match problem.message() {
                message if message.starts_with("missing field") => message,
                message if message.starts_with("unknown field") => "unknown key",
                _ => "wrong type or value",
            };
            invalid("blueprint.invalid", line(problem.span()), cause)
        })?;
        if file.format != FORMAT {
            return Err(invalid("blueprint.invalid", "format", "format must be 1"));
        }
        if !is_name(&file.name) {
            return Err(invalid("blueprint.name", "name", "not a name: a-z, 0-9 and -, at most 63"));
        }
        if file.version == 0 {
            return Err(invalid("blueprint.invalid", "version", "version starts at 1"));
        }
        if file.steps.is_empty() || file.steps.len() > MAX_STEPS {
            return Err(invalid("blueprint.invalid", "steps", "needs 1 to 200 steps"));
        }
        let mut ids = BTreeSet::new();
        let mut steps = Vec::with_capacity(file.steps.len());
        for (index, step) in file.steps.into_iter().enumerate() {
            if !is_name(&step.id) || !ids.insert(step.id.clone()) {
                return Err(invalid("blueprint.name", format!("step {} id", index + 1), "invalid or repeated"));
            }
            let id = step.id;
            let at = |key: &str| format!("step {id} {key}");
            // Any language, but nothing that hides or reorders what is read.
            if step.title.trim().is_empty()
                || step.title.chars().count() > MAX_TITLE_CHARS
                || INVISIBLE.is_match(&step.title)
            {
                return Err(invalid("blueprint.invalid", at("title"), "needs 1 to 200 visible characters"));
            }
            let command = |key: &str, text: String| {
                // Anything else could make the plan on screen differ from what runs.
                if text.trim().is_empty() || text.len() > MAX_COMMAND_BYTES || !printable(&text) {
                    let cause = "needs 1 to 8192 printable ASCII characters, tabs or line feeds";
                    return Err(invalid("blueprint.command", at(key), cause));
                }
                Ok(text)
            };
            let check = command("check", step.check)?;
            let action = command("action", step.action)?;
            let verify = command("verify", step.verify)?;
            let reverse = match step.reverse {
                Reverse::Command(text) => Some(command("reverse", text)?),
                Reverse::Never(false) => None,
                Reverse::Never(true) => {
                    return Err(invalid("blueprint.invalid", at("reverse"), "must be a command or false"));
                }
            };
            steps.push(Step { id, title: step.title, root: step.root, check, action, verify, reverse });
        }
        Ok(Blueprint { name: file.name, version: file.version, steps })
    }

    /// The blueprint's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The blueprint's own version, which a manifest pins.
    pub fn version(&self) -> u32 {
        self.version
    }

    /// The steps in the order they run.
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }
}

fn invalid(code: &'static str, affects: impl Into<String>, cause: &str) -> Error {
    Error::new(code).affects(affects).cause(cause)
}

fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 63
        && text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn printable(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_graphic() || matches!(b, b' ' | b'\n' | b'\t'))
}
