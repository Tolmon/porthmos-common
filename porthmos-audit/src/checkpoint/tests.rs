use std::fs;

use chrono::Utc;
use serde_json::json;

use super::*;
use crate::{Actor, AuditLog, Entry, GENESIS, Outcome, seal};

const KEY: &[u8] = b"kept somewhere the log writer cannot reach";

fn entry(text: &str) -> Entry {
    Entry::new(Actor::User, "probe", Outcome::Ok).with_payload(json!(text))
}

#[test]
fn a_checkpoint_holds_while_the_history_it_signed_is_there() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("audit.jsonl");
    let log = AuditLog::open(&path, Utc::now).unwrap();
    let first = log.append(entry("one")).unwrap();
    let checkpoint = Checkpoint::sign(&first, KEY);
    log.append(entry("two")).unwrap();
    assert!(checkpoint.verify(&path, KEY).unwrap());
    assert!(!checkpoint.verify(&path, b"another key").unwrap());
    let stored = serde_json::to_string(&checkpoint).unwrap();
    assert_eq!(serde_json::from_str::<Checkpoint>(&stored).unwrap(), checkpoint);
}

#[test]
fn a_rebuilt_chain_passes_verify_but_fails_the_checkpoint() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("audit.jsonl");
    let log = AuditLog::open(&path, Utc::now).unwrap();
    let checkpoint = Checkpoint::sign(&log.append(entry("delete")).unwrap(), KEY);
    let forged = seal(entry("nothing"), 0, Utc::now(), GENESIS).unwrap();
    fs::write(&path, format!("{}\n", forged.to_line())).unwrap();
    assert!(matches!(crate::verify(&path).unwrap(), crate::Verdict::Intact { records: 1 }));
    assert!(!checkpoint.verify(&path, KEY).unwrap());
}

#[test]
fn a_checkpoint_fails_on_a_broken_log() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("audit.jsonl");
    let log = AuditLog::open(&path, Utc::now).unwrap();
    let checkpoint = Checkpoint::sign(&log.append(entry("one")).unwrap(), KEY);
    let mut text = fs::read_to_string(&path).unwrap();
    text.push_str("junk\n");
    fs::write(&path, text).unwrap();
    assert!(!checkpoint.verify(&path, KEY).unwrap());
}

#[test]
fn a_checkpoint_fails_when_a_record_before_it_is_removed_and_the_damage_is_marked_as_recovered() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("audit.jsonl");
    let log = AuditLog::open(&path, Utc::now).unwrap();
    log.append(entry("one")).unwrap();
    log.append(entry("two")).unwrap();
    let signed = log.append(entry("three")).unwrap();
    let checkpoint = Checkpoint::sign(&signed, KEY);
    let text = fs::read_to_string(&path).unwrap();
    let kept: Vec<&str> = text.lines().enumerate().filter(|(index, _)| *index != 1).map(|(_, line)| line).collect();
    let marker = Entry::new(Actor::System, "chain_break", Outcome::Failed);
    let marker = seal(marker, signed.seq + 1, Utc::now(), &signed.hash).unwrap();
    fs::write(&path, format!("{}\n{}\n", kept.join("\n"), marker.to_line())).unwrap();
    assert!(matches!(crate::verify(&path).unwrap(), crate::Verdict::Recovered { .. }));
    assert!(!checkpoint.verify(&path, KEY).unwrap());
}

#[test]
fn a_checkpoint_fails_when_the_oldest_records_are_cut_off() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("audit.jsonl");
    let log = AuditLog::open(&path, Utc::now).unwrap();
    log.append(entry("one")).unwrap();
    let checkpoint = Checkpoint::sign(&log.append(entry("two")).unwrap(), KEY);
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("{}\n", text.lines().nth(1).unwrap())).unwrap();
    assert!(!checkpoint.verify(&path, KEY).unwrap());
}
