//! Finding plaintext secrets. Pattern matching cannot prove a string is harmless; it catches what it knows.

use std::collections::BTreeSet;

use porthmos_redact::{Kind, Redactor, redact_prose, redact_text};
use toml_edit::{Item, Value};

use crate::model::SecretRef;

/// Whether a variable or key name says its value is a secret.
pub(crate) fn secret_name(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    ["PASSWORD", "PASSWD", "PWD", "SECRET", "TOKEN", "KEY", "CREDENTIAL"].iter().any(|part| name.contains(part))
        || name.split(['_', '-', '.']).any(|word| word == "PASS")
}

// `scheme://user:password@host`, also with an empty user, which the redactor does not look for.
fn url_with_password(value: &str) -> bool {
    value.split("://").skip(1).any(|rest| {
        let authority = rest.split(['/', '?', '#', ' ']).next().unwrap_or_default();
        authority.rsplit_once('@').is_some_and(|(user, _)| user.split_once(':').is_some_and(|(_, p)| !p.is_empty()))
    })
}

/// The lines of `text` that hold something recognised as a credential, in a value, a key or a comment.
pub(crate) fn scan(text: &str, document: &toml_edit::Document<&str>) -> BTreeSet<usize> {
    let mut lines = BTreeSet::new();
    let numbers = Lines::new(text);
    // Keys and comments. `name=value` is left out here: TOML itself is made of those.
    let shapes = Redactor::new().without(Kind::SecretValue);
    for (index, line) in text.lines().enumerate() {
        let comment = line.trim_start().strip_prefix('#');
        if comment.is_some_and(|comment| redact_prose(comment).total > 0) || url_with_password(line) {
            lines.insert(index + 1);
        }
    }
    // Over the whole text, because a private key spans lines.
    let redacted = shapes.text(text);
    if redacted.total > 0 {
        let first = text.lines().zip(redacted.text.lines()).position(|(before, after)| before != after);
        lines.insert(first.map_or(1, |index| index + 1));
    }
    // Decoded values, so that an escape does not hide a shape.
    strings(document.as_item(), "", &mut |_, value, start| {
        if SecretRef::parse(value).is_none() && (redact_text(value).total > 0 || url_with_password(value)) {
            lines.insert(numbers.at(start));
        }
    });
    lines
}

/// Line numbers by position, found once: a hostile file can have a problem on every line.
pub(crate) struct Lines(Vec<usize>);

impl Lines {
    pub fn new(text: &str) -> Lines {
        Lines(text.match_indices('\n').map(|(offset, _)| offset).collect())
    }

    pub fn at(&self, offset: usize) -> usize {
        self.0.partition_point(|newline| *newline < offset) + 1
    }
}

/// Calls `found` with the key, the text and the position of every string value.
pub(crate) fn strings(item: &Item, key: &str, found: &mut impl FnMut(&str, &str, usize)) {
    fn value(item: &Value, key: &str, found: &mut impl FnMut(&str, &str, usize)) {
        match item {
            Value::String(text) => found(key, text.value(), item.span().map_or(0, |span| span.start)),
            Value::Array(array) => array.iter().for_each(|element| value(element, key, found)),
            Value::InlineTable(table) => table.iter().for_each(|(key, element)| value(element, key, found)),
            _ => {}
        }
    }
    match item {
        Item::Value(inner) => value(inner, key, found),
        Item::Table(table) => table.iter().for_each(|(key, item)| strings(item, key, found)),
        Item::ArrayOfTables(array) => {
            array.iter().flat_map(|table| table.iter()).for_each(|(key, item)| strings(item, key, found))
        }
        Item::None => {}
    }
}
