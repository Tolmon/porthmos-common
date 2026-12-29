use porthmos_redact::Redactor;

use crate::Error;

#[test]
fn a_bad_pattern_has_a_code_and_says_why() {
    let error = Error::from(Redactor::new().with_pattern("broken", "(").unwrap_err());
    assert_eq!(error.code, "redact.bad_pattern");
    assert!(error.cause.is_some_and(|cause| !cause.is_empty()));
}
