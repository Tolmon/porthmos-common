//! Blueprints: a TOML file of steps, each with a check, an action, a verification and maybe a reverse,
//! for Debian and Ubuntu. [`Blueprint::parse`] treats the text as untrusted, [`plan`] finds out what is
//! missing, [`apply`] changes only that, and [`revert`] undoes what `apply` changed.
//!
//! No error holds command text or command output: either may contain secrets. A failed step of a [`Report`]
//! carries its redacted [`ErrorOutput`] beside the error.
#![warn(missing_docs)]

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;

mod engine;
mod format;
mod text;

pub use engine::{Checks, Outcome, Plan, PlannedStep, Report, apply, plan, revert};
pub use format::{Blueprint, FORMAT, MAX_BYTES, MAX_COMMAND_BYTES, MAX_STEPS, Step};
pub use text::ErrorOutput;

/// The `ssh-ca` blueprint: a server trusts the CA named in `/etc/porthmos/ssh-ca`. See the README.
pub const SSH_CA: &str = include_str!("../blueprints/ssh-ca.toml");
