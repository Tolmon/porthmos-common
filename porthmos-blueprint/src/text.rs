//! Text from outside, before a person sees it.

use std::{fmt, sync::LazyLock};

use porthmos_redact::redact_text;
use regex::Regex;

// How much of the end of a command's error output is searched for secrets, and how much is kept.
const SCANNED_BYTES: usize = 64 * 1024;
const KEPT_BYTES: usize = 2 * 1024;

/// Control, bidirectional, zero width and other characters that do not show, and unassigned ones.
pub(crate) static INVISIBLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[\p{Cc}\p{Cf}\p{Co}\p{Cn}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}]").expect("built-in pattern")
});

// Terminal escape sequences, whole: their tail would otherwise stick to the next word and hide a token.
static ESCAPE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|[ -/]*[0-~])").expect("built-in pattern"));

/// The end of what a failed command wrote to stderr: at most 2 KiB, secrets replaced, no control
/// characters but line feeds and tabs. Redaction is pattern matching, so it can miss a secret: show this to
/// the person who ran the blueprint, and do not store or log it. `Debug` does not print it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ErrorOutput(String);

impl ErrorOutput {
    pub(crate) fn new(stderr: &[u8]) -> ErrorOutput {
        let tail = String::from_utf8_lossy(&stderr[stderr.len().saturating_sub(SCANNED_BYTES)..]);
        let plain = ESCAPE.replace_all(&tail, "").replace('\r', "\n");
        // Cleaned before redaction, so that a hidden character cannot split a secret.
        let clean = INVISIBLE.replace_all(&plain, |found: &regex::Captures| match &found[0] {
            keep @ ("\n" | "\t") => keep.to_owned(),
            _ => String::new(),
        });
        // Redacted before it is cut, so that the cut cannot separate a secret from what gives it away.
        let redacted = redact_text(&clean).text;
        let mut start = redacted.len().saturating_sub(KEPT_BYTES);
        while !redacted.is_char_boundary(start) {
            start += 1;
        }
        ErrorOutput(redacted[start..].trim().to_owned())
    }

    /// The text to show; empty when the command wrote nothing.
    pub fn text(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ErrorOutput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "ErrorOutput({} bytes, not shown)", self.0.len())
    }
}
