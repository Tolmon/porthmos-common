use std::time::Duration;

use crate::CaError;

/// Lifetime of a certificate unless a request asks for another.
pub const DEFAULT_LIFETIME: Duration = Duration::from_secs(8 * 3600);
/// Longest lifetime the CA signs.
pub const MAX_LIFETIME: Duration = Duration::from_secs(24 * 3600);
/// A role principal is this followed by a role name.
pub const ROLE_PREFIX: &str = "porthmos-role:";
/// The user principal is this followed by the user's name. An account lists the users who may log in to it.
pub const USER_PREFIX: &str = "porthmos-user:";

/// What a session opened with the certificate may do beyond running commands. Default: nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Extensions {
    /// `permit-pty`: an interactive terminal.
    pub pty: bool,
    /// `permit-port-forwarding`: tunnels.
    pub port_forwarding: bool,
    /// `permit-agent-forwarding`: the server may use the user's SSH agent.
    pub agent_forwarding: bool,
}

/// One certificate to sign.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    /// The device's public key, in OpenSSH one-line form.
    pub public_key: &'a str,
    /// Who the certificate is for: the principal `porthmos-user:<user>` and the key id `user:<user>/<device>`.
    pub user: &'a str,
    /// The device holding the private key.
    pub device: &'a str,
    /// Role names, without [`ROLE_PREFIX`]. At least one.
    pub roles: &'a [&'a str],
    /// How long from signing until expiry, in whole seconds.
    pub lifetime: Duration,
    /// What the session may do.
    pub extensions: Extensions,
}

impl Request<'_> {
    pub(crate) fn check(&self) -> Result<(), CaError> {
        let name = |s: &str| {
            (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        };
        let role = |s: &&str| {
            (1..=32).contains(&s.len())
                && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-".contains(&b))
        };
        if !name(self.user) || !name(self.device) {
            return Err(CaError::Name);
        }
        // An empty principal list would be valid for every account on older servers.
        if !(1..=32).contains(&self.roles.len()) || !self.roles.iter().all(role) {
            return Err(CaError::Role);
        }
        if self.lifetime < Duration::from_secs(1) || self.lifetime > MAX_LIFETIME {
            return Err(CaError::Lifetime);
        }
        Ok(())
    }
}
