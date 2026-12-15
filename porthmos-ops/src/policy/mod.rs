use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use crate::{Operation, Risk, Tier};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    // Only reading tools run; anything that changes a server is refused.
    ReadOnly,
    Ask,
    #[default]
    Auto,
    Allow,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectionRule {
    pub allow: Option<BTreeSet<String>>,
    pub deny: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    pub allow: BTreeSet<String>,
    pub deny: BTreeSet<String>,
    pub connections: BTreeMap<String, ConnectionRule>,
    pub default_timeout: Duration,
    pub max_timeout: Duration,
    pub output_cap: usize,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            allow: BTreeSet::new(),
            deny: BTreeSet::new(),
            connections: BTreeMap::new(),
            default_timeout: Duration::from_secs(30),
            max_timeout: Duration::from_secs(120),
            output_cap: 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DenyReason {
    ToolDenied,
    ToolNotAllowed,
    ConnectionDenied,
    RiskNotPermitted,
    CommandDenied,
}

impl DenyReason {
    pub fn as_str(self) -> &'static str {
        match self {
            DenyReason::ToolDenied => "tool_denied",
            DenyReason::ToolNotAllowed => "tool_not_allowed",
            DenyReason::ConnectionDenied => "connection_denied",
            DenyReason::RiskNotPermitted => "risk_not_permitted",
            DenyReason::CommandDenied => "command_denied",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    NeedsConsent,
    Deny(DenyReason),
}

impl Policy {
    /// `mode` is the effective one, already held under the subject's grant ceiling (`Grants::effective`).
    /// `None` means read-only. No subject kind skips the check.
    pub fn decide(&self, operation: &Operation, mode: Option<Mode>) -> Decision {
        let tool = operation.name.as_str();
        if matches!(mode, None | Some(Mode::ReadOnly)) && operation.risk != Risk::Read {
            return Decision::Deny(DenyReason::RiskNotPermitted);
        }
        if self.deny.contains(tool) {
            return Decision::Deny(DenyReason::ToolDenied);
        }
        if !self.allow.is_empty() && !self.allow.contains(tool) {
            return Decision::Deny(DenyReason::ToolNotAllowed);
        }
        if let Some(rule) = self.connections.get(&operation.resource) {
            let listed_out = rule.allow.as_ref().is_some_and(|allow| !allow.contains(tool));
            if rule.deny.contains(tool) || listed_out {
                return Decision::Deny(DenyReason::ConnectionDenied);
            }
        }
        match mode {
            _ if operation.tier == Some(Tier::Prod) => Decision::NeedsConsent,
            Some(Mode::Ask) => Decision::NeedsConsent,
            Some(Mode::Auto) if operation.risk == Risk::Execute => Decision::NeedsConsent,
            _ => Decision::Allow,
        }
    }

    pub fn timeout_for(&self, requested: Option<Duration>) -> Duration {
        requested.unwrap_or(self.default_timeout).min(self.max_timeout)
    }
}

#[cfg(test)]
mod tests;
