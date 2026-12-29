use porthmos_ops::DenyReason;

use crate::Error;

#[test]
fn every_denial_has_a_code_ending_in_its_reason() {
    use DenyReason::*;
    for reason in [ToolDenied, ToolNotAllowed, ConnectionDenied, RiskNotPermitted, CommandDenied] {
        assert_eq!(Error::from(reason).code, format!("tool.denied.{}", reason.as_str()));
    }
}
