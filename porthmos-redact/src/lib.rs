//! Removes secrets from text before it leaves the machine: logs, command output, files, messages.
//!
//! It finds private keys, auth and cookie headers, passwords in URLs, `name=value` secrets and common token
//! shapes, and can withhold whole files by path. It is pattern matching: it lowers the chance of a leak and
//! cannot promise that none is left.
//!
//! ```
//! use porthmos_redact::{PathRules, Redactor, redact_text};
//!
//! let redacted = redact_text("DB_PASSWORD=hunter2");
//! assert_eq!(redacted.text, "DB_PASSWORD=[REDACTED:secret_value]");
//!
//! let redactor = Redactor::new().with_pattern("ticket", r"TCK-\d+")?;
//! assert_eq!(redactor.text("see TCK-1234").text, "see [REDACTED:ticket]");
//!
//! assert!(PathRules::default().withheld("/home/me/.ssh/id_work"));
//! # Ok::<(), porthmos_redact::PatternError>(())
//! ```
#![warn(missing_docs)]

mod files;
mod glob;
mod text;

pub use files::{PathRules, Redaction, WithheldReason, redact_bytes, redact_file};
pub use text::{Kind, MAX_INPUT_BYTES, PatternError, Redacted, Redactor, redact_prose, redact_text};
