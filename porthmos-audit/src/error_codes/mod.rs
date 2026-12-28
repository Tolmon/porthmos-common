use porthmos_error::Error;

use crate::log::AuditError;
use crate::record::EntryError;

impl From<EntryError> for Error {
    fn from(error: EntryError) -> Self {
        Error::new(match error {
            EntryError::SummaryTooLong => "audit.summary_too_long",
            EntryError::SummaryHasControlCharacter => "audit.summary_control_character",
        })
    }
}

impl From<AuditError> for Error {
    fn from(error: AuditError) -> Self {
        match error {
            AuditError::Entry(entry) => entry.into(),
            AuditError::Io(io) => Error::new("audit.io").cause(io),
        }
    }
}

#[cfg(test)]
mod tests;
