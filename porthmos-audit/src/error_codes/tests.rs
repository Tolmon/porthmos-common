use porthmos_error::Error;

use crate::log::AuditError;
use crate::record::EntryError;

fn parts(error: impl Into<Error>) -> (String, Option<String>) {
    let error = error.into();
    (error.code.into_owned(), error.cause)
}

#[test]
fn every_audit_error_has_a_code() {
    let entries = [
        (EntryError::SummaryTooLong, "audit.summary_too_long"),
        (EntryError::SummaryHasControlCharacter, "audit.summary_control_character"),
    ];
    for (error, code) in entries {
        assert_eq!(parts(error), (code.to_string(), None));
        assert_eq!(parts(AuditError::Entry(error)), (code.to_string(), None));
    }
    let io = AuditError::Io(std::io::Error::other("disk full"));
    assert_eq!(parts(io), ("audit.io".to_string(), Some("disk full".to_string())));
}
