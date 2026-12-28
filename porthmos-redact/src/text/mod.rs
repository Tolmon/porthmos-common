use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use regex::{Captures, Regex};

/// The most bytes [`redact_bytes`](crate::redact_bytes) accepts. [`redact_text`] and [`redact_prose`] take a
/// string of any length and run every pattern over all of it, so cap untrusted input before calling them.
pub const MAX_INPUT_BYTES: usize = 4 * 1024 * 1024;

const PLACEHOLDER_PREFIX: &str = "[REDACTED:";
const SECRET_NAME_PARTS: &str =
    "password|passwd|pwd|secret|token|api[_-]?key|access[_-]?key|private[_-]?key|credential";

/// What was removed. Its [`name`](Kind::name) is what the placeholder `[REDACTED:name]` shows.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Kind {
    /// A PEM private key block.
    PrivateKey,
    /// The value of an `Authorization`, `Cookie` or `Set-Cookie` header.
    AuthHeader,
    /// The password in `scheme://user:password@host`.
    UrlPassword,
    /// The value of a `name=value` or `name: value` pair whose name suggests a secret.
    SecretValue,
    /// An AWS access key id.
    AwsKey,
    /// A GitHub token.
    GithubToken,
    /// A GitLab personal access token (`glpat-`).
    GitlabToken,
    /// An npm access token (`npm_`).
    NpmToken,
    /// An `sk-` API key, the shape OpenAI and Anthropic use.
    SkKey,
    /// An account key, shared access key or SAS signature in an Azure connection string or URL.
    AzureKey,
    /// A Slack token.
    SlackToken,
    /// A Stripe live key.
    StripeKey,
    /// A Google API key.
    GoogleKey,
    /// A JSON Web Token.
    Jwt,
    /// A pattern added with [`Redactor::with_pattern`], holding its name.
    Custom(String),
}

impl Kind {
    /// The kind as text, such as `private_key`.
    pub fn name(&self) -> &str {
        match self {
            Kind::PrivateKey => "private_key",
            Kind::AuthHeader => "auth_header",
            Kind::UrlPassword => "url_password",
            Kind::SecretValue => "secret_value",
            Kind::AwsKey => "aws_key",
            Kind::GithubToken => "github_token",
            Kind::GitlabToken => "gitlab_token",
            Kind::NpmToken => "npm_token",
            Kind::SkKey => "sk_key",
            Kind::AzureKey => "azure_key",
            Kind::SlackToken => "slack_token",
            Kind::StripeKey => "stripe_key",
            Kind::GoogleKey => "google_key",
            Kind::Jwt => "jwt",
            Kind::Custom(name) => name,
        }
    }
}

impl std::fmt::Display for Kind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.name())
    }
}

/// The result of a redaction.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Redacted {
    /// The text with every secret replaced by a placeholder.
    pub text: String,
    /// How many secrets were replaced.
    pub total: usize,
    /// How many of each kind were replaced.
    pub kinds: BTreeMap<Kind, usize>,
}

type Counts = BTreeMap<Kind, usize>;

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("built-in redaction pattern")
}

fn placeholder(kind: &Kind) -> String {
    format!("{PLACEHOLDER_PREFIX}{kind}]")
}

// The whole value, or a secret glued to a placeholder would pass as hidden.
fn already_redacted(value: &str) -> bool {
    let kind = value.strip_prefix(PLACEHOLDER_PREFIX).and_then(|rest| rest.strip_suffix(']'));
    kind.is_some_and(|kind| !kind.contains(['[', ']']))
}

static PRIVATE_KEY: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?(?:-----END [A-Z0-9 ]*PRIVATE KEY-----|\z)")
});

static AUTH_HEADER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r#"(?i)\b((?:proxy-)?authorization|set-cookie|cookie)(["']?[ \t]*:[ \t]*["']?)([^\r\n"']+)"#)
});

static URL_PASSWORD: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"(?i)\b([a-z][a-z0-9+.\-]*://[^\s:/@"']+:)([^\s@/"']+)(@)"#));

static SECRET_VALUE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&format!(
        r#"(?i)\b([a-z0-9_.\-]*(?:{SECRET_NAME_PARTS})[a-z0-9_.\-]*|auth)(["']?[ \t]*[=:][ \t]*)(?:"([^"\r\n]*)"|'([^'\r\n]*)'|([^\s,;&"']+))"#
    ))
});

static AZURE_KEY: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"(?i)(\b(?:AccountKey|SharedAccessKey)=|[?&;]sig=)([^\s;&"',]{20,})"#));

static TOKEN_SHAPES: LazyLock<Vec<(Kind, Regex)>> = LazyLock::new(|| {
    vec![
        (Kind::AwsKey, pattern(r"\b(?:AKIA|ASIA|AGPA|AIDA|AROA|ANPA|ANVA|AIPA)[A-Z0-9]{16}\b")),
        (Kind::GithubToken, pattern(r"\b(?:gh[pousr]_[A-Za-z0-9]{36,255}|github_pat_[A-Za-z0-9_]{22,255})")),
        (Kind::GitlabToken, pattern(r"\bglpat-[A-Za-z0-9_\-]{20,}")),
        (Kind::NpmToken, pattern(r"\bnpm_[A-Za-z0-9]{36,}")),
        (Kind::SkKey, pattern(r"\bsk-[A-Za-z0-9_\-]{20,}")),
        (Kind::SlackToken, pattern(r"\bxox[abprs]-[A-Za-z0-9\-]{10,}")),
        (Kind::StripeKey, pattern(r"\b[sr]k_live_[A-Za-z0-9]{16,}")),
        (Kind::GoogleKey, pattern(r"\bAIza[0-9A-Za-z_\-]{35}")),
        (Kind::Jwt, pattern(r"\beyJ[A-Za-z0-9_\-]{5,}\.[A-Za-z0-9_\-]{5,}\.[A-Za-z0-9_\-]{5,}")),
    ]
});

fn replace(
    text: &str, regex: &Regex, kind: &Kind, counts: &mut Counts, rebuild: impl Fn(&Captures) -> Option<String>,
) -> String {
    regex
        .replace_all(text, |captures: &Captures| match rebuild(captures) {
            Some(replacement) => {
                *counts.entry(kind.clone()).or_default() += 1;
                replacement
            }
            None => captures[0].to_string(),
        })
        .into_owned()
}

fn rebuild_secret_value(captures: &Captures) -> Option<String> {
    let (quote, value) = if let Some(value) = captures.get(3) {
        ("\"", value.as_str())
    } else if let Some(value) = captures.get(4) {
        ("'", value.as_str())
    } else {
        ("", captures.get(5)?.as_str())
    };
    if value.is_empty() || already_redacted(value) {
        return None;
    }
    Some(format!("{}{}{quote}{}{quote}", &captures[1], &captures[2], placeholder(&Kind::SecretValue)))
}

/// A pattern that [`Redactor::with_pattern`] could not compile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternError(String);

impl std::fmt::Display for PatternError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for PatternError {}

/// The built-in patterns, less the ones switched off, plus the caller's own.
#[derive(Debug, Clone, Default)]
pub struct Redactor {
    off: BTreeSet<Kind>,
    custom: Vec<(Kind, Regex)>,
}

impl Redactor {
    /// Every built-in pattern and none of your own.
    pub fn new() -> Redactor {
        Redactor::default()
    }

    /// Stops looking for `kind`, built-in or added. Another pattern may still match the same text.
    pub fn without(mut self, kind: Kind) -> Redactor {
        self.off.insert(kind);
        self
    }

    /// Also replaces every match of `regex` (the syntax of the `regex` crate) with `[REDACTED:name]`. Added
    /// patterns run after the built-in ones.
    pub fn with_pattern(mut self, name: impl Into<String>, regex: &str) -> Result<Redactor, PatternError> {
        let regex = Regex::new(regex).map_err(|error| PatternError(error.to_string()))?;
        self.custom.push((Kind::Custom(name.into()), regex));
        Ok(self)
    }

    /// Like [`redact_text`], with this redactor's patterns.
    pub fn text(&self, text: &str) -> Redacted {
        self.redact(text, false)
    }

    /// Like [`redact_prose`], with this redactor's patterns.
    pub fn prose(&self, text: &str) -> Redacted {
        self.redact(text, true)
    }
}

/// Removes secrets from `text` with the built-in patterns. For bytes of unknown size or encoding, use
/// [`redact_bytes`](crate::redact_bytes); see [`MAX_INPUT_BYTES`].
pub fn redact_text(text: &str) -> Redacted {
    Redactor::new().text(text)
}

/// Like [`redact_text`], for what a person typed. In running text a word such as "token" or "password"
/// followed by a colon is usually just a word, so `name: value` is only removed when the value could be a
/// secret (a symbol, or a digit in a longer word, or a very long word); `name=value` and quoted values
/// always are.
pub fn redact_prose(text: &str) -> Redacted {
    Redactor::new().prose(text)
}

fn looks_like_a_secret(value: &str) -> bool {
    let has_digit = value.chars().any(|character| character.is_ascii_digit());
    let has_symbol = value.chars().any(|character| !character.is_alphanumeric());
    has_symbol || (has_digit && value.chars().count() >= 8) || value.chars().count() >= 20
}

// Real `sk-` keys mix capitals and digits, which keeps page slugs that start with "sk-" (Slovak) intact.
fn looks_like_a_key(value: &str) -> bool {
    value.chars().any(|character| character.is_ascii_uppercase())
        && value.chars().any(|character| character.is_ascii_digit())
}

impl Redactor {
    fn apply(
        &self, text: &mut String, regex: &Regex, kind: &Kind, counts: &mut Counts,
        rebuild: impl Fn(&Captures) -> Option<String>,
    ) {
        if !self.off.contains(kind) {
            *text = replace(text, regex, kind, counts, rebuild);
        }
    }

    fn redact(&self, text: &str, prose: bool) -> Redacted {
        let mut counts = Counts::new();
        let mut current = text.to_string();
        let whole = |kind: &Kind| Some(placeholder(kind));
        let kind = Kind::PrivateKey;
        self.apply(&mut current, &PRIVATE_KEY, &kind, &mut counts, |_| whole(&kind));
        let kind = Kind::AuthHeader;
        self.apply(&mut current, &AUTH_HEADER, &kind, &mut counts, |captures| {
            (!already_redacted(&captures[3])).then(|| format!("{}{}{}", &captures[1], &captures[2], placeholder(&kind)))
        });
        let kind = Kind::UrlPassword;
        self.apply(&mut current, &URL_PASSWORD, &kind, &mut counts, |captures| {
            (!already_redacted(&captures[2])).then(|| format!("{}{}{}", &captures[1], placeholder(&kind), &captures[3]))
        });
        // Before the name=value rule, which would otherwise claim `SharedAccessKey=`.
        let kind = Kind::AzureKey;
        self.apply(&mut current, &AZURE_KEY, &kind, &mut counts, |captures| {
            Some(format!("{}{}", &captures[1], placeholder(&kind)))
        });
        let kind = Kind::SecretValue;
        self.apply(&mut current, &SECRET_VALUE, &kind, &mut counts, |captures| {
            let spoken = prose
                && captures
                    .get(5)
                    .is_some_and(|value| captures[2].contains(':') && !looks_like_a_secret(value.as_str()));
            if spoken { None } else { rebuild_secret_value(captures) }
        });
        for (kind, regex) in TOKEN_SHAPES.iter() {
            self.apply(&mut current, regex, kind, &mut counts, |captures| {
                (*kind != Kind::SkKey || looks_like_a_key(&captures[0])).then(|| placeholder(kind))
            });
        }
        for (kind, regex) in &self.custom {
            self.apply(&mut current, regex, kind, &mut counts, |captures| {
                (!captures[0].is_empty()).then(|| placeholder(kind))
            });
        }
        let total = counts.values().sum();
        Redacted { text: current, total, kinds: counts }
    }
}

#[cfg(test)]
mod tests;
