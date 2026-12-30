use porthmos_error::Error;

use crate::DenyReason;

/// The caller adds what was refused with [`Error::affects`].
impl From<DenyReason> for Error {
    fn from(reason: DenyReason) -> Self {
        Error::new(match reason {
            DenyReason::ToolDenied => "tool.denied.tool_denied",
            DenyReason::ToolNotAllowed => "tool.denied.tool_not_allowed",
            DenyReason::ConnectionDenied => "tool.denied.connection_denied",
            DenyReason::RiskNotPermitted => "tool.denied.risk_not_permitted",
            DenyReason::CommandDenied => "tool.denied.command_denied",
        })
    }
}

#[cfg(test)]
mod tests;
