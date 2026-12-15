//! The operation and permission model: who is asking (`Subject`), what for (`Operation`), and what is
//! allowed (`Policy`, `Grants`). Pure types and functions; tools, consent and approval stay in the apps.

mod caution;
mod grants;
mod operation;
mod policy;
mod subject;

pub use caution::rules::{CommandRules, Ruling, is_read_only};
pub use caution::{Caution, caution, elevates};
pub use grants::{Grant, Grants, looser, mode_word, parse_mode, stricter};
pub use operation::{Operation, Privilege, Risk, Tier};
pub use policy::{ConnectionRule, Decision, DenyReason, Mode, Policy};
pub use subject::{OWNER_ROLE, Subject, SubjectKind};
