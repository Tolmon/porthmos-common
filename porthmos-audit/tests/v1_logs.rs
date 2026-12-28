//! Logs written by porthmos-audit 0.4 (format 1), rotated and with a chain break, must keep reading and
//! verifying. The files under `fixtures/v1` were written by that code; never regenerate them.

use std::fs;
use std::path::PathBuf;

use chrono::{DateTime, TimeZone, Utc};
use porthmos_audit::{Actor, AuditLog, Entry, Outcome, Verdict, read, record_hash, verify};

const FILES: [&str; 4] = ["audit.jsonl", "audit.jsonl.1", "audit.jsonl.2", "audit.jsonl.3"];

fn clock() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 5, 6, 7, 8, 9).unwrap()
}

fn copy() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v1");
    for name in FILES {
        fs::copy(fixtures.join(name), dir.path().join(name)).unwrap();
    }
    let path = dir.path().join(FILES[0]);
    (dir, path)
}

#[test]
fn every_old_record_reads_with_its_hash_and_layout_intact() {
    let (dir, path) = copy();
    let (records, verdict) = read(&path, usize::MAX).unwrap();
    assert!(!matches!(verdict, Verdict::Broken { .. }), "{verdict:?}");
    let lines: Vec<String> = FILES
        .iter()
        .flat_map(|name| {
            let text = fs::read_to_string(dir.path().join(name)).unwrap();
            text.lines().rev().map(str::to_string).collect::<Vec<_>>()
        })
        .collect();
    // one damaged line is in the files and in no record
    assert_eq!((records.len(), lines.len()), (14, 15));
    for record in &records {
        assert_eq!(record_hash(record), record.hash);
        assert!(lines.contains(&record.to_line()), "{}", record.to_line());
    }
}

#[test]
fn old_fields_are_read_as_the_payload() {
    let (_dir, path) = copy();
    let (records, _) = read(&path, usize::MAX).unwrap();
    let last = &records[0];
    assert_eq!(last.v, 1);
    assert_eq!(last.payload["connection"], "");
    assert_eq!(last.payload["summary"], "call 9: grep \"a\\b\" /var/log — σφάλμα");
    assert_eq!(last.payload["redactions"], 9);
    assert_eq!(last.payload["output_bytes"], u64::MAX - 9);
}

#[test]
fn an_old_log_with_a_break_is_recovered_and_opening_it_adds_nothing() {
    let (dir, path) = copy();
    let damaged = FILES.iter().map(|name| verify(&dir.path().join(name)).unwrap());
    let recovered: Vec<Verdict> = damaged.filter(|verdict| !matches!(verdict, Verdict::Intact { .. })).collect();
    assert!(matches!(recovered[..], [Verdict::Recovered { .. }]), "{recovered:?}");
    let before = fs::read(&path).unwrap();
    AuditLog::open(&path, clock).unwrap();
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn a_new_record_chains_onto_an_old_log() {
    let (_dir, path) = copy();
    let (old, _) = read(&path, 1).unwrap();
    let new = AuditLog::open(&path, clock).unwrap().append(entry()).unwrap();
    assert_eq!((new.seq, &new.prev), (old[0].seq + 1, &old[0].hash));
    let (records, verdict) = read(&path, usize::MAX).unwrap();
    assert_eq!(records.len(), 15);
    assert!(!matches!(verdict, Verdict::Broken { .. }), "{verdict:?}");
}

fn entry() -> Entry {
    Entry::new(Actor::User, "probe", Outcome::Ok).with_payload(serde_json::json!({ "summary": "after the upgrade" }))
}
