//! Appends one entry to a log, checks the chain and lists the newest records.
//!
//! `cargo run -p porthmos-audit --example audit -- /tmp/demo/audit.jsonl`

use std::path::PathBuf;

use porthmos_audit::{Actor, AuditLog, Entry, Outcome, Rotation, read};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = PathBuf::from(std::env::args_os().nth(1).ok_or("usage: audit <log file>")?);
    let log = AuditLog::open_with(&path, chrono::Utc::now, Rotation::new(1024 * 1024, 3))?;
    let entry = Entry::new(Actor::Agent("assistant".into()), "delete_file", Outcome::Requested)
        .with_payload(serde_json::json!({ "path": "/tmp/x" }));
    log.append(entry)?;

    let (records, verdict) = read(&path, 10)?;
    for record in records {
        println!("{}", record.to_line());
    }
    println!("{verdict:?}");
    Ok(())
}
