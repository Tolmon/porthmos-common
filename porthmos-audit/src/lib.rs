//! An append-only audit log: one JSON record per line, each chained to the one before with SHA-256.
//!
//! ```
//! use porthmos_audit::{Actor, AuditLog, Checkpoint, Entry, Outcome, Verdict, verify};
//!
//! # let dir = std::env::temp_dir().join(format!("porthmos-audit-doc-{}", std::process::id()));
//! let path = dir.join("audit.jsonl");
//! let log = AuditLog::open(&path, chrono::Utc::now)?;
//! let entry = Entry::new(Actor::User, "delete_file", Outcome::Ok)
//!     .with_payload(serde_json::json!({ "path": "/tmp/x" }));
//! let record = log.append(entry)?;
//! assert!(matches!(verify(&path)?, Verdict::Intact { .. }));
//!
//! // Keep the checkpoint and its key away from whoever can write the log.
//! let checkpoint = Checkpoint::sign(&record, b"a secret key");
//! assert!(checkpoint.verify(&path, b"a secret key")?);
//! # std::fs::remove_dir_all(dir)?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # What the chain protects against
//!
//! The hash chain alone ([`verify`], [`read`]) shows **accidental damage** (a torn write, a bad disk) and
//! edits by someone who does **not** rewrite what follows them. It is not tamper-proof: anyone who can write
//! the file can change a record and rebuild every hash after it, cut records off the end, or delete the log.
//! No key is involved in it.
//!
//! For tamper evidence, sign a [`Checkpoint`] now and then and keep it somewhere the log's writer cannot
//! change. It shows that the history up to that record is still the one that was signed. It says nothing about
//! records after it, and history before a chain-break marker is only covered by checkpoints taken before the
//! break.
//!
//! # Blocking
//!
//! The API is blocking: it takes a file lock and `fsync`s every append. From async code, use
//! `spawn_blocking` or your runtime's equivalent.
//!
//! # Formats
//!
//! New records are format 2: time, sequence, actor, action, outcome and your payload. Format 1 records, with
//! their fixed fields, are read and verified as before, the fields showing up in the payload. A program built
//! on format 1 reads format 2 lines as damage.
#![warn(missing_docs)]

mod checkpoint;
mod log;
mod record;
mod verify;

pub use checkpoint::Checkpoint;
pub use log::{AuditError, AuditLog, Rotation};
pub use record::{
    Actor, Entry, EntryError, FORMAT_VERSION, GENESIS, MAX_TEXT_CHARS, Outcome, Record, record_hash, seal,
};
pub use verify::{Verdict, read, verify};
