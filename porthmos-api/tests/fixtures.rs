//! The fixture runner. `fixtures/node-api/vN` holds every message of wire version N as it goes over the wire;
//! `fixtures/invalid` holds messages that are refused, named `<error code>.<case>.json`.

use std::{collections::BTreeSet, fs, path::Path};

use porthmos_api::{API_VERSIONS, Message, decode, encode};
use serde_json::Value;

fn files(dir: &str) -> Vec<(String, Vec<u8>)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(dir);
    let files: Vec<_> = fs::read_dir(&dir)
        .unwrap_or_else(|error| panic!("{}: {error}", dir.display()))
        .map(|entry| entry.unwrap())
        .map(|entry| (entry.file_name().into_string().unwrap(), fs::read(entry.path()).unwrap()))
        .collect();
    assert!(!files.is_empty(), "{} holds no fixture", dir.display());
    files
}

#[test]
fn every_message_of_every_supported_version_reads_and_writes_unchanged() {
    for version in API_VERSIONS {
        let mut types = BTreeSet::new();
        for (name, bytes) in files(&format!("node-api/v{version}")) {
            let message = decode(&bytes).unwrap_or_else(|error| panic!("v{version}/{name}: {error}"));
            let wire: Value = serde_json::from_slice(&bytes).unwrap();
            let written: Value = serde_json::from_slice(&encode(&message).unwrap()).unwrap();
            assert_eq!(written, wire, "v{version}/{name}");
            types.insert(match message {
                Message::Hello(_) => "hello",
                Message::Asking { .. } => "asking",
            });
        }
        assert_eq!(types, BTreeSet::from(["asking", "hello"]), "v{version} misses a message");
    }
}

#[test]
fn each_invalid_message_is_refused_with_its_code() {
    for (name, bytes) in files("invalid") {
        let (code, _) = name.trim_end_matches(".json").rsplit_once('.').unwrap();
        assert_eq!(decode(&bytes).expect_err(&name).code, code, "{name}");
    }
}
