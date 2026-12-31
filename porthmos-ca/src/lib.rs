#![doc = include_str!("../README.md")]
#![warn(missing_docs)]

mod error;
mod key;
mod request;

pub use error::CaError;
pub use key::{CaKey, Issued};
pub use request::{DEFAULT_LIFETIME, Extensions, MAX_LIFETIME, ROLE_PREFIX, Request, USER_PREFIX};

#[cfg(test)]
mod tests;
