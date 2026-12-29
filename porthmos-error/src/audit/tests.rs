use crate::Error;

use porthmos_audit::{AuditError, EntryError};

fn parts(error: impl Into<Error>) -> (String, Option<String>) {
    let error = error.into();
    (error.code.into_owned(), error.cause)
}

#[test]
fn every_audit_error_has_a_code() {
    let entries = [
        (EntryError::TextTooLong, "audit.text_too_long"),
        (EntryError::ControlCharacter, "audit.control_character"),
        (EntryError::EmptyRole, "audit.empty_role"),
        (EntryError::Fraction, "audit.payload_fraction"),
        (EntryError::TooDeep, "audit.payload_too_deep"),
        (EntryError::TooLarge, "audit.entry_too_large"),
    ];
    for (error, code) in entries {
        assert_eq!(parts(error), (code.to_string(), None));
        assert_eq!(parts(AuditError::Entry(error)), (code.to_string(), None));
    }
    let io = AuditError::Io(std::io::Error::other("disk full"));
    assert_eq!(parts(io), ("audit.io".to_string(), Some("disk full".to_string())));
}
