//! Blueprints: a TOML file of steps, each with a check, an action, a verification and maybe a reverse,
//! for Debian and Ubuntu. [`Blueprint::parse`] treats the text as untrusted, [`plan`] finds out what is
//! missing, [`apply`] changes only that, and [`revert`] undoes what `apply` changed.
//!
//! No error holds command text or command output: either may contain secrets.
#![warn(missing_docs)]

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;

mod engine;
mod format;

pub use engine::{Checks, Outcome, Plan, PlannedStep, Report, apply, plan, revert};
pub use format::{Blueprint, FORMAT, MAX_BYTES, MAX_COMMAND_BYTES, MAX_STEPS, Step};
