use std::{fmt, io};

/// Why a CA operation was refused. No variant carries key material or a passphrase.
#[derive(Debug)]
pub enum CaError {
    /// Reading or writing the key or serial file failed.
    Io(io::Error),
    /// The key library refused: bad key text, wrong passphrase or failed signing.
    Ssh(ssh_key::Error),
    /// The CA passphrase is empty.
    EmptyPassphrase,
    /// The CA key file is not an encrypted Ed25519 private key.
    UnsafeKey,
    /// Other accounts on this machine can read or change the CA key file.
    KeyPermissions,
    /// The serial file is missing or does not hold a number. Signing would repeat serials.
    Serial,
    /// The user or device name is empty, too long or has characters outside `A-Z a-z 0-9 . _ -`.
    Name,
    /// No role, too many roles, or a role outside `a-z 0-9 _ -`.
    Role,
    /// The lifetime is under one second or over [`MAX_LIFETIME`](crate::MAX_LIFETIME).
    Lifetime,
    /// The key to certify is not an Ed25519 public key, or is the CA's own.
    SubjectKey,
}

impl fmt::Display for CaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "CA file: {error}"),
            Self::Ssh(error) => write!(f, "SSH key: {error}"),
            Self::EmptyPassphrase => f.write_str("the CA passphrase is empty"),
            Self::UnsafeKey => f.write_str("the CA key is not an encrypted Ed25519 key"),
            Self::KeyPermissions => f.write_str("the CA key file is open to other accounts"),
            Self::Serial => f.write_str("the CA serial file is missing or unreadable"),
            Self::Name => f.write_str("invalid user or device name"),
            Self::Role => f.write_str("invalid role list"),
            Self::Lifetime => f.write_str("certificate lifetime out of range"),
            Self::SubjectKey => f.write_str("only another Ed25519 public key can be certified"),
        }
    }
}

impl std::error::Error for CaError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Ssh(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for CaError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<ssh_key::Error> for CaError {
    fn from(error: ssh_key::Error) -> Self {
        Self::Ssh(error)
    }
}
