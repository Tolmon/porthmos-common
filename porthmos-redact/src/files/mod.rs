use std::path::Path;
use std::sync::LazyLock;

use crate::glob::{Glob, normalize};
use crate::text::{MAX_INPUT_BYTES, Redacted, Redactor};

const BUILT_IN_GLOBS: &[&str] = &[
    ".env",
    ".env.*",
    "*.pem",
    "*.key",
    "*.p12",
    "*.pfx",
    "id_rsa",
    "id_ed25519",
    "id_ecdsa",
    "id_dsa",
    ".netrc",
    ".pgpass",
    ".git-credentials",
    ".npmrc",
    ".pypirc",
    "credentials",
    "shadow",
    "gshadow",
    "*.kdbx",
];
const SSH_FOLDER: &str = ".ssh";
const SSH_PUBLIC_SUFFIX: &str = ".pub";
const SSH_PUBLIC_NAMES: &[&str] = &["known_hosts", "config", "authorized_keys"];
const PARENT: &str = "..";
const MAX_EXTRA_GLOB_CHARS: usize = 512;

static BUILT_INS: LazyLock<Vec<Glob>> =
    LazyLock::new(|| BUILT_IN_GLOBS.iter().map(|pattern| Glob::new(pattern)).collect());

/// Why content was held back instead of redacted.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum WithheldReason {
    /// The path names a file that holds secrets.
    SecretPath,
    /// More than [`MAX_INPUT_BYTES`] bytes.
    TooLarge,
    /// Not UTF-8, or it contains a NUL.
    NotText,
}

/// Redacted content, or the reason there is none.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Redaction {
    /// The content, redacted.
    Clean(Redacted),
    /// Nothing of the content may be sent.
    Withheld(WithheldReason),
}

/// Which files are withheld whole: built-in names such as `.env`, `*.pem` and private keys under `.ssh`,
/// plus the caller's globs (`*`, `**`, `?`). `default()` is the built-in names only.
#[derive(Clone, Default)]
pub struct PathRules {
    extras: Vec<Glob>,
}

impl PathRules {
    /// Adds `extra_globs` to the built-in names. A glob without a `/` matches the file name only. Blank globs
    /// and globs over 512 characters are ignored.
    pub fn new(extra_globs: impl IntoIterator<Item = impl AsRef<str>>) -> PathRules {
        let extras = extra_globs
            .into_iter()
            .filter_map(|pattern| {
                let pattern = pattern.as_ref().trim();
                let usable = !pattern.is_empty() && pattern.chars().count() <= MAX_EXTRA_GLOB_CHARS;
                usable.then(|| Glob::new(pattern))
            })
            .collect();
        PathRules { extras }
    }

    /// Like [`withheld`](Self::withheld), for a [`Path`]. Bytes that are not Unicode are replaced before matching.
    pub fn withheld_path(&self, path: &Path) -> bool {
        self.withheld(&path.to_string_lossy())
    }

    /// Whether the file at `path` must not be sent. Matching ignores case and takes `\` as `/`; a path with
    /// `..` is always withheld.
    pub fn withheld(&self, path: &str) -> bool {
        let normalized = normalize(path);
        let normalized = normalized.trim_end_matches('/');
        let mut components: Vec<&str> = normalized.split('/').collect();
        if components.contains(&PARENT) {
            return true;
        }
        let name = components.pop().unwrap_or("");
        if components.contains(&SSH_FOLDER) && !name.ends_with(SSH_PUBLIC_SUFFIX) && !SSH_PUBLIC_NAMES.contains(&name) {
            return true;
        }
        BUILT_INS.iter().chain(self.extras.iter()).any(|glob| glob.matches_normalized(normalized))
    }
}

impl Redactor {
    /// Like [`redact_bytes`], with this redactor's patterns.
    pub fn bytes(&self, bytes: &[u8]) -> Redaction {
        if bytes.len() > MAX_INPUT_BYTES {
            return Redaction::Withheld(WithheldReason::TooLarge);
        }
        match std::str::from_utf8(bytes) {
            Ok(text) if !text.contains('\0') => Redaction::Clean(self.text(text)),
            _ => Redaction::Withheld(WithheldReason::NotText),
        }
    }

    /// Like [`redact_file`], with this redactor's patterns.
    pub fn file(&self, path: &str, bytes: &[u8], rules: &PathRules) -> Redaction {
        if rules.withheld(path) {
            return Redaction::Withheld(WithheldReason::SecretPath);
        }
        self.bytes(bytes)
    }
}

/// Redacts `bytes`, or withholds them if they are over [`MAX_INPUT_BYTES`] or not text.
pub fn redact_bytes(bytes: &[u8]) -> Redaction {
    Redactor::new().bytes(bytes)
}

/// Like [`redact_bytes`], but withholds the file whole if `rules` say its `path` holds secrets.
pub fn redact_file(path: &str, bytes: &[u8], rules: &PathRules) -> Redaction {
    Redactor::new().file(path, bytes, rules)
}

#[cfg(test)]
mod tests;
