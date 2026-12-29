use std::{borrow::Cow, fmt};

use serde::{Deserialize, Serialize};

#[cfg(feature = "audit")]
mod audit;
#[cfg(feature = "ops")]
mod ops;
#[cfg(feature = "redact")]
mod redact;

/// The one error shape. Lower repos return a code; the desktop turns code, affects and fix into text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Error {
    /// Stable dotted code such as `connection.refused`; also the i18n key. Never renamed once released.
    pub code: Cow<'static, str>,
    /// The underlying error text. Never put secrets here: it is shown and logged after redaction.
    pub cause: Option<String>,
    /// What is affected, such as `server web-1`.
    pub affects: String,
    /// i18n key of the suggested fix, such as `connection.check_host`.
    pub fix: Option<Cow<'static, str>>,
}

impl Error {
    pub fn new(code: &'static str) -> Self {
        Self { code: Cow::Borrowed(code), cause: None, affects: String::new(), fix: None }
    }

    pub fn cause(mut self, cause: impl fmt::Display) -> Self {
        self.cause = Some(cause.to_string());
        self
    }

    pub fn affects(mut self, affects: impl Into<String>) -> Self {
        self.affects = affects.into();
        self
    }

    pub fn fix(mut self, fix: &'static str) -> Self {
        self.fix = Some(Cow::Borrowed(fix));
        self
    }

    /// Logs the error as a `warn` event with the code as a field and no formatted text.
    pub fn warn(&self) {
        tracing::warn!(code = %self.code, affects = %self.affects, "error");
    }
}

impl fmt::Display for Error {
    /// Untranslated form for logs and tests; the desktop renders the user-facing text from the parts.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.code)?;
        if !self.affects.is_empty() {
            write!(f, " ({})", self.affects)?;
        }
        match &self.cause {
            Some(cause) => write!(f, ": {cause}"),
            None => Ok(()),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests;
