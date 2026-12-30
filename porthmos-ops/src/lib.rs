//! The operation and permission model: who is asking (`Subject`), what for (`Operation`), and what is
//! allowed (`Policy`, `Grants`). Pure types and functions; tools, consent and approval stay in the apps.

mod error;
mod grants;
mod operation;
mod policy;
mod subject;

pub use grants::{Grant, Grants, looser, mode_word, parse_mode, stricter};
pub use operation::{Operation, Risk, Tier};
pub use policy::{ConnectionRule, Decision, DenyReason, Mode, Policy};
// Re-exported so the desktop keeps its imports; the rules themselves live in their own crate.
pub use porthmos_shell_risk::{Caution, CommandRules, Ruling, caution, elevates, is_read_only};
pub use subject::{OWNER_ROLE, Subject, SubjectKind};
