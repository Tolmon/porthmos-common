use porthmos_audit::{AuditError, EntryError};

use crate::Error;

impl From<EntryError> for Error {
    fn from(error: EntryError) -> Self {
        Error::new(match error {
            EntryError::TextTooLong => "audit.text_too_long",
            EntryError::ControlCharacter => "audit.control_character",
            EntryError::EmptyRole => "audit.empty_role",
            EntryError::Fraction => "audit.payload_fraction",
            EntryError::TooDeep => "audit.payload_too_deep",
            EntryError::TooLarge => "audit.entry_too_large",
            _ => "audit.entry",
        })
    }
}

impl From<AuditError> for Error {
    fn from(error: AuditError) -> Self {
        match error {
            AuditError::Entry(entry) => entry.into(),
            AuditError::Io(io) => Error::new("audit.io").cause(io),
            other => Error::new("audit.failed").cause(other),
        }
    }
}

#[cfg(test)]
mod tests;
