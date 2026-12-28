# porthmos-audit

An append-only audit log: one JSON record per line, each chained to the one before with SHA-256. It rotates files, locks across processes and verifies the chain.

A plain hash chain shows accidental damage, not an attacker who can rewrite the file: keep a signed `Checkpoint` elsewhere for that. The API blocks, so call it from `spawn_blocking` in async code.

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

## License

MIT OR Apache-2.0, at your option: see the `LICENSE-MIT` and `LICENSE-APACHE` files. Versions released earlier under MIT alone stay MIT; the dual licence covers new versions.
