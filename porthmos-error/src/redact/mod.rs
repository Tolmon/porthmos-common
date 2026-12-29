use porthmos_redact::PatternError;

use crate::Error;

impl From<PatternError> for Error {
    fn from(error: PatternError) -> Self {
        Error::new("redact.bad_pattern").cause(error)
    }
}

#[cfg(test)]
mod tests;
