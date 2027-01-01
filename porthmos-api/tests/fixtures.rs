//! The fixture runner. `fixtures/node-api/vN` holds every message of wire version N as it goes over the wire;
//! `fixtures/invalid` holds messages that are refused, named `<error code>.<case>.json`.

use std::{collections::BTreeSet, fs, path::Path};

use porthmos_api::{
    API_VERSION, API_VERSIONS, Message, control, decode, discovery, encode, metrics, negotiate, processes, secret,
    write,
};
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
                Message::Request { .. } => "request",
                Message::Refused { .. } => "refused",
                Message::Events { .. } => "events",
                Message::EventBatch { .. } => "event_batch",
            });
        }
        assert_eq!(
            types,
            BTreeSet::from(["asking", "event_batch", "events", "hello", "refused", "request"]),
            "v{version} misses a message"
        );
    }
}

#[test]
fn each_invalid_message_is_refused_with_its_code() {
    for (name, bytes) in files("invalid") {
        let (code, _) = name.trim_end_matches(".json").rsplit_once('.').unwrap();
        assert_eq!(decode(&bytes).expect_err(&name).code, code, "{name}");
        assert_eq!(control::decode(&bytes).expect_err(&name).code, code, "{name}");
        assert_eq!(discovery::decode(&bytes).expect_err(&name).code, code, "{name}");
        assert_eq!(metrics::decode(&bytes).expect_err(&name).code, code, "{name}");
        assert_eq!(write::decode(&bytes).expect_err(&name).code, code, "{name}");
        assert_eq!(secret::decode(&bytes).expect_err(&name).code, code, "{name}");
        assert_eq!(processes::decode(&bytes).expect_err(&name).code, code, "{name}");
    }
}

#[test]
fn every_control_message_reads_and_writes_unchanged() {
    let mut types = BTreeSet::new();
    for version in API_VERSIONS {
        for (name, bytes) in files(&format!("node-api/control/v{version}")) {
            let message = control::decode(&bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
            let mut wire: Value = serde_json::from_slice(&bytes).unwrap();
            let written: Value = serde_json::from_slice(&control::encode(&message).unwrap()).unwrap();
            assert_eq!(written, wire, "{name}");
            wire["added_later"] = Value::Bool(true);
            assert_eq!(control::decode(&serde_json::to_vec(&wire).unwrap()), Ok(message.clone()), "{name}");
            types.insert(match message {
                control::Message::Control { .. } => "control",
                control::Message::ControlPage { .. } => "control_page",
                control::Message::Tasks { .. } => "tasks",
                control::Message::TaskPage { .. } => "task_page",
            });
        }
    }
    assert_eq!(types, BTreeSet::from(["control", "control_page", "task_page", "tasks"]));
}

#[test]
fn every_discovery_message_reads_and_writes_unchanged() {
    let mut types = BTreeSet::new();
    for version in API_VERSIONS {
        for (name, bytes) in files(&format!("node-api/discovery/v{version}")) {
            let message = discovery::decode(&bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
            let mut wire: Value = serde_json::from_slice(&bytes).unwrap();
            let written: Value = serde_json::from_slice(&discovery::encode(&message).unwrap()).unwrap();
            assert_eq!(written, wire, "{name}");
            wire["added_later"] = Value::Bool(true);
            assert_eq!(discovery::decode(&serde_json::to_vec(&wire).unwrap()), Ok(message.clone()), "{name}");
            types.insert(match message {
                discovery::Message::Discovery { .. } => "discovery",
                discovery::Message::DiscoveryReport { .. } => "discovery_report",
            });
        }
    }
    assert_eq!(types, BTreeSet::from(["discovery", "discovery_report"]));
}

#[test]
fn every_metrics_message_reads_and_writes_unchanged() {
    let mut types = BTreeSet::new();
    for version in API_VERSIONS {
        for (name, bytes) in files(&format!("node-api/metrics/v{version}")) {
            let message = metrics::decode(&bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
            let mut wire: Value = serde_json::from_slice(&bytes).unwrap();
            let written: Value = serde_json::from_slice(&metrics::encode(&message).unwrap()).unwrap();
            assert_eq!(written, wire, "{name}");
            wire["added_later"] = Value::Bool(true);
            assert_eq!(metrics::decode(&serde_json::to_vec(&wire).unwrap()), Ok(message.clone()), "{name}");
            types.insert(match message {
                metrics::Message::Metrics { .. } => "metrics",
                metrics::Message::MetricsPage { .. } => "metrics_page",
            });
        }
    }
    assert_eq!(types, BTreeSet::from(["metrics", "metrics_page"]));
}

#[test]
fn a_scrape_is_bounded_in_count_text_and_numbers() {
    use metrics::{MAX_SAMPLE_SERIES, Scrape, Series, decode_scrape, encode_scrape};
    let series = |name: &str, value| Series { endpoint: "127.0.0.1:9100/metrics".into(), name: name.into(), value };
    let with = |series| Scrape { series, truncated: false };
    let fine = with(vec![series("up{job=\"a\"}", 1.0)]);
    assert_eq!(decode_scrape(&encode_scrape(&fine).unwrap()), Ok(fine));
    for over in [
        vec![series("up", 1.0); MAX_SAMPLE_SERIES + 1],
        vec![series("up", f64::NAN)],
        vec![series("up", f64::INFINITY)],
        vec![series("a\nb", 1.0)],
        vec![series(&"a".repeat(discovery::MAX_NAME_BYTES + 1), 1.0)],
    ] {
        assert!(encode_scrape(&with(over.clone())).is_err(), "{over:?}");
    }
}

#[test]
fn a_page_is_bounded_and_rises_up_to_its_cursor() {
    use discovery::MAX_NAME_BYTES;
    use metrics::{ContainerState, MAX_SAMPLE_CONTAINERS, MAX_SAMPLES, Message, Sample, decode, encode};
    let at = |at| Sample { at, ..Sample::default() };
    let page = |samples, next| Message::MetricsPage { samples, next };
    assert!(encode(&page(vec![at(1), at(2)], Some(3))).is_ok());
    let container = ContainerState { name: "a".into(), state: "running".into(), ..ContainerState::default() };
    let with = |containers| Sample { containers: Some(containers), ..Sample::default() };
    for over in [
        page(vec![at(2), at(1)], None),
        page(vec![at(1), at(1)], None),
        page(vec![at(2)], Some(2)),
        page((0..=MAX_SAMPLES as u64).map(at).collect(), None),
        page(vec![with(vec![container.clone(); MAX_SAMPLE_CONTAINERS + 1])], None),
        page(vec![with(vec![ContainerState { name: "a".repeat(MAX_NAME_BYTES + 1), ..container.clone() }])], None),
        page(vec![with(vec![ContainerState { state: "a\nb".into(), ..container.clone() }])], None),
    ] {
        assert!(encode(&over).is_err(), "{over:?}");
        assert!(decode(&serde_json::to_vec(&over).unwrap()).is_err());
    }
}

#[test]
fn a_report_is_bounded_in_count_text_and_size() {
    use discovery::{Disk, MAX_DISKS, MAX_NAME_BYTES, Report, decode_report, encode_report};
    let disk = |mount: String| Disk { mount, device: "d".into(), total: 1, used: 1 };
    let with = |disks| Report { disks, ..Report::default() };
    assert!(decode_report(&encode_report(&with(vec![disk("/".into())])).unwrap()).is_ok());
    for (over, code) in [
        (with(vec![disk("/".into()); MAX_DISKS + 1]), "api.invalid_message"),
        (with(vec![disk("a".repeat(MAX_NAME_BYTES + 1))]), "api.invalid_message"),
        (with(vec![disk("a\nb".into())]), "api.invalid_message"),
    ] {
        match encode_report(&over) {
            Err(error) => assert_eq!(error.code, code),
            Ok(_) => panic!("{over:?}"),
        }
        assert!(decode_report(&serde_json::to_vec(&over).unwrap()).is_err());
    }
}

#[test]
fn containers_are_bounded_like_the_rest_and_none_is_not_unknown() {
    use discovery::{Container, MAX_CONTAINERS, MAX_PORTS, Port, Report, decode_report, encode_report};
    let with = |containers| Report { containers: Some(containers), ..Report::default() };
    for report in [Report::default(), with(vec![])] {
        assert_eq!(decode_report(&encode_report(&report).unwrap()), Ok(report));
    }
    for over in [
        vec![Container::default(); MAX_CONTAINERS + 1],
        vec![Container { ports: vec![Port::default(); MAX_PORTS + 1], ..Container::default() }],
        vec![Container { image: "a\nb".into(), ..Container::default() }],
        vec![Container { ports: vec![Port { protocol: "\n".into(), ..Port::default() }], ..Container::default() }],
    ] {
        assert!(encode_report(&with(over.clone())).is_err(), "{over:?}");
        assert!(decode_report(&serde_json::to_vec(&with(over)).unwrap()).is_err());
    }
}

/// A peer from the future: more versions, and fields we have never heard of.
#[test]
fn a_newer_peer_is_understood_at_our_version() {
    let hello = br#"{"type":"hello","api_versions":{"start":1,"end":9},"product_version":"porthmos 9.0.0","new":1}"#;
    let Message::Hello(peer) = decode(hello).unwrap() else { panic!("not a hello") };
    assert_eq!(negotiate(&API_VERSIONS, &peer), Ok(API_VERSION));
    for (name, bytes) in files(&format!("node-api/v{API_VERSION}")) {
        let mut wire: Value = serde_json::from_slice(&bytes).unwrap();
        wire["added_later"] = Value::Bool(true);
        let newer = decode(&serde_json::to_vec(&wire).unwrap());
        assert_eq!(newer, decode(&bytes), "{name}");
    }
}

#[test]
fn every_write_message_reads_and_writes_unchanged() {
    let mut types = BTreeSet::new();
    for version in API_VERSIONS {
        for (name, bytes) in files(&format!("node-api/write/v{version}")) {
            let message = write::decode(&bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
            let mut wire: Value = serde_json::from_slice(&bytes).unwrap();
            let written: Value = serde_json::from_slice(&write::encode(&message).unwrap()).unwrap();
            assert_eq!(written, wire, "{name}");
            wire["added_later"] = Value::Bool(true);
            assert_eq!(write::decode(&serde_json::to_vec(&wire).unwrap()), Ok(message.clone()), "{name}");
            types.insert(match message {
                write::Message::SetItem { .. } => "set_item",
                write::Message::RemoveItem { .. } => "remove_item",
                write::Message::QueueTask { .. } => "queue_task",
                write::Message::Changed { .. } => "changed",
                write::Message::TaskQueued { .. } => "task_queued",
            });
        }
    }
    assert_eq!(types, BTreeSet::from(["changed", "queue_task", "remove_item", "set_item", "task_queued"]));
}

#[test]
fn a_write_is_bounded_and_carries_no_roles() {
    let set = |name: &str, roles: &str| {
        format!(
            r#"{{"type":"set_item","subject":{{"kind":"user","id":"ann"{roles}}},"operation_id":"a","epoch":0,"kind":"desired","name":"{name}","body":{{}}}}"#
        )
    };
    assert!(write::decode(set("web", "").as_bytes()).is_ok());
    for over in [set("", ""), set(&"a".repeat(129), ""), set("a\\nb", ""), set("web", r#","roles":["owner"]"#)] {
        assert!(write::decode(over.as_bytes()).is_err(), "{over}");
    }
}

#[test]
fn every_secret_message_reads_and_writes_unchanged() {
    let mut types = BTreeSet::new();
    for version in API_VERSIONS {
        for (name, bytes) in files(&format!("node-api/secret/v{version}")) {
            let message = secret::decode(&bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
            let mut wire: Value = serde_json::from_slice(&bytes).unwrap();
            let written: Value = serde_json::from_slice(&secret::encode(&message).unwrap()).unwrap();
            assert_eq!(written, wire, "{name}");
            wire["added_later"] = Value::Bool(true);
            assert_eq!(secret::decode(&serde_json::to_vec(&wire).unwrap()), Ok(message.clone()), "{name}");
            types.insert(match message {
                secret::Message::SetSecret { .. } => "set_secret",
                secret::Message::DeleteSecret { .. } => "delete_secret",
                secret::Message::SecretSet { .. } => "secret_set",
                secret::Message::SecretDeleted { .. } => "secret_deleted",
                secret::Message::ListSecrets { .. } => "list_secrets",
                secret::Message::SecretList { .. } => "secret_list",
            });
        }
    }
    let all = ["delete_secret", "list_secrets", "secret_deleted", "secret_list", "secret_set", "set_secret"];
    assert_eq!(types, BTreeSet::from(all));
}

#[test]
fn a_secret_list_is_bounded_and_rises_up_to_its_cursor() {
    use secret::{Listed, MAX_LISTED, MAX_REFERENCE_BYTES, Message, decode, encode};
    let named = |reference: String| Listed { reference, version: 1 };
    let list = |secrets, next: Option<&str>| Message::SecretList { secrets, next: next.map(String::from) };
    // The longest page still fits in a message.
    let longest: Vec<_> = (0..MAX_LISTED).map(|n| named(format!("{n:0>MAX_REFERENCE_BYTES$}"))).collect();
    let next = longest.last().unwrap().reference.clone();
    let page = encode(&list(longest, Some(&next))).unwrap();
    assert!(page.len() <= porthmos_api::MAX_MESSAGE_BYTES && decode(&page).is_ok());
    let a = || named("a".into());
    for over in [
        list(vec![named("b".into()), a()], None),
        list(vec![a(), a()], None),
        list(vec![named("b".into())], Some("a")),
        list((0..=MAX_LISTED).map(|n| named(format!("{n:04}"))).collect(), None),
        list(vec![named("a\nb".into())], None),
        list(vec![named("a".repeat(MAX_REFERENCE_BYTES + 1))], None),
    ] {
        assert!(encode(&over).is_err(), "{over:?}");
        assert!(decode(&serde_json::to_vec(&over).unwrap()).is_err());
    }
}

#[test]
fn a_secret_is_bounded_and_never_shown() {
    let value = "hunter2-correct-horse";
    let set = |reference: &str| {
        format!(
            r#"{{"type":"set_secret","subject":{{"kind":"user","id":"ann"}},"operation_id":"a","epoch":0,"reference":"{reference}","value":"{value}"}}"#
        )
    };
    let longest = format!("secret://{0}/{0}/{0}", "a".repeat(63));
    let message = secret::decode(set(&longest).as_bytes()).unwrap();
    assert!(!format!("{message:?}").contains("hunter2"), "{message:?}");
    for over in [set(""), set(&format!("{longest}a")), set("a\\nb")] {
        let error = secret::decode(over.as_bytes()).unwrap_err();
        assert!(!format!("{error:?} {error}").contains("hunter2"), "{error:?}");
    }
    // Not a string: the parser's own message would quote it.
    let number = set(&longest).replace(&format!("\"{value}\""), "987654321");
    let error = secret::decode(number.as_bytes()).unwrap_err();
    assert!(!format!("{error:?} {error}").contains("987654321"), "{error:?}");
}

#[test]
fn every_processes_message_reads_and_writes_unchanged() {
    let mut types = BTreeSet::new();
    for version in API_VERSIONS {
        for (name, bytes) in files(&format!("node-api/processes/v{version}")) {
            let message = processes::decode(&bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
            let mut wire: Value = serde_json::from_slice(&bytes).unwrap();
            let written: Value = serde_json::from_slice(&processes::encode(&message).unwrap()).unwrap();
            assert_eq!(written, wire, "{name}");
            wire["added_later"] = Value::Bool(true);
            assert_eq!(processes::decode(&serde_json::to_vec(&wire).unwrap()), Ok(message.clone()), "{name}");
            types.insert(match message {
                processes::Message::Processes { .. } => "processes",
                processes::Message::ProcessesPage { .. } => "processes_page",
            });
        }
    }
    assert_eq!(types, BTreeSet::from(["processes", "processes_page"]));
}

#[test]
fn a_process_list_is_bounded_in_count_text_and_size() {
    use discovery::MAX_NAME_BYTES;
    use processes::{MAX_COMMAND_BYTES, MAX_PROCESSES, Message, Process, decode, encode};
    let page = |processes| Message::ProcessesPage {
        at: 1,
        uid: 1000,
        processes,
        more: false,
        truncated: false,
        problem: None,
    };
    let command = |command: String| Process { command, ..Process::default() };
    assert!(encode(&page(vec![command("a".repeat(MAX_COMMAND_BYTES))])).is_ok());
    for over in [
        vec![Process::default(); MAX_PROCESSES + 1],
        vec![command("a".repeat(MAX_COMMAND_BYTES + 1))],
        vec![command("a\nb".into())],
        vec![Process { name: "a".repeat(MAX_NAME_BYTES + 1), ..Process::default() }],
        vec![Process { user: Some("a\u{1b}b".into()), ..Process::default() }],
    ] {
        assert!(encode(&page(over.clone())).is_err(), "{over:?}");
        assert!(decode(&serde_json::to_vec(&page(over)).unwrap()).is_err());
    }
    // Too long for one message: the sender splits it into pages.
    let long = vec![command("a".repeat(MAX_COMMAND_BYTES)); 40];
    assert_eq!(encode(&page(long)).unwrap_err().code, "api.message_too_large");
}
