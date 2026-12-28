use std::path::Path;

use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::record::Record;
use crate::verify::{Verdict, read};

/// A keyed signature (HMAC-SHA256) over one record's place in the chain. Store it away from the log; see the
/// crate docs for what it proves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Checkpoint {
    /// The signed record's sequence number.
    pub seq: u64,
    /// The signed record's hash.
    pub hash: String,
    /// HMAC over `seq` and `hash`, in hex.
    pub mac: String,
}

fn mac(seq: u64, hash: &str, key: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC takes a key of any length");
    mac.update(format!("{seq}:{hash}").as_bytes());
    format!("{:x}", mac.finalize().into_bytes())
}

// Takes the same time wherever the two differ.
fn same(left: &str, right: &str) -> bool {
    left.len() == right.len() && left.bytes().zip(right.bytes()).fold(0, |diff, (a, b)| diff | (a ^ b)) == 0
}

impl Checkpoint {
    /// Signs `record`, normally the one [`AuditLog::append`](crate::AuditLog::append) just returned.
    pub fn sign(record: &Record, key: &[u8]) -> Checkpoint {
        Checkpoint { seq: record.seq, hash: record.hash.clone(), mac: mac(record.seq, &record.hash, key) }
    }

    /// Whether this checkpoint was signed with `key`, its record is still in the log at `path` or its rotated
    /// files, and the chain there is not broken. It is also `false` once rotation has dropped the record.
    /// Blocks.
    pub fn verify(&self, path: &Path, key: &[u8]) -> std::io::Result<bool> {
        if !same(&self.mac, &mac(self.seq, &self.hash, key)) {
            return Ok(false);
        }
        let (records, verdict) = read(path, usize::MAX)?;
        let present = records.iter().any(|record| record.seq == self.seq && record.hash == self.hash);
        Ok(present && !matches!(verdict, Verdict::Broken { .. }))
    }
}

#[cfg(test)]
mod tests;
