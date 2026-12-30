# porthmos-audit

An append-only audit log: one JSON record per line, each chained to the one before with SHA-256. It rotates files, locks across processes and verifies the chain.

A plain hash chain shows accidental damage, not an attacker who can rewrite the file: keep a signed `Checkpoint` elsewhere for that. The API blocks, so call it from `spawn_blocking` in async code.

## What is recorded

Each record has a format version, a sequence number, the time, an actor (user, system or an agent with a role), an action, an outcome, your own JSON payload and two hashes. Texts are limited to 500 characters and may not hold control characters; payload numbers must be integers; a whole line is at most 64 KiB. A refused entry writes nothing.

- Files are rotated at 10 MiB and 5 old ones are kept by default (`Rotation`).
- On Unix, new log files are readable by their owner only (mode `0600`).
- Records written by porthmos-audit 0.4 (format 1) are still read and verified. A 0.4 program reads newer records as damage, so do not downgrade over an existing log.
- `chrono` times and `serde_json` values are part of the public API.
- Needs Rust 1.89 or newer.

## Example

```rust
use porthmos_audit::{Actor, AuditLog, Checkpoint, Entry, Outcome, Verdict, verify};

let dir = std::env::temp_dir().join("audit-example");
let path = dir.join("audit.jsonl");
let log = AuditLog::open(&path, chrono::Utc::now)?;
let entry = Entry::new(Actor::User, "delete_file", Outcome::Ok)
    .with_payload(serde_json::json!({ "path": "/tmp/x" }));
let record = log.append(entry)?;
assert!(matches!(verify(&path)?, Verdict::Intact { .. }));

// Keep the checkpoint and its key away from whoever can write the log.
let checkpoint = Checkpoint::sign(&record, b"a secret key");
assert!(checkpoint.verify(&path, b"a secret key")?);
```

A runnable version is in [`examples/audit.rs`](https://github.com/Tolmon/porthmos-common/blob/main/porthmos-audit/examples/audit.rs).

## License

MIT OR Apache-2.0, at your option: see the `LICENSE-MIT` and `LICENSE-APACHE` files. Versions released earlier under MIT alone stay MIT; the dual licence covers new versions.
