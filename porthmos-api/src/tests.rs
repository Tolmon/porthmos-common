use porthmos_ops::{Subject, SubjectKind};

use super::*;

fn hello(start: u32, end: u32) -> Hello {
    Hello { api_versions: start..=end, product_version: "porthmos-node 0.7.2".into(), capabilities: Vec::new() }
}

#[test]
fn the_highest_common_version_is_used() {
    assert_eq!(negotiate(&(1..=3), &hello(2, 5)), Ok(3));
    assert_eq!(negotiate(&(3..=5), &hello(1, 3)), Ok(3));
    assert_eq!(negotiate(&API_VERSIONS, &Hello::new("porthmos 0.1.0")), Ok(API_VERSION));
}

#[test]
fn no_common_version_says_which_side_to_update() {
    let old = negotiate(&(3..=5), &hello(1, 2)).unwrap_err();
    assert_eq!((old.code.as_ref(), old.affects.as_str()), ("api.peer_too_old", "porthmos-node 0.7.2"));
    let new = negotiate(&(3..=5), &hello(6, 8)).unwrap_err();
    assert_eq!(new.code, "api.peer_too_new");
}

#[test]
fn a_message_over_the_size_cap_is_refused_before_it_is_parsed() {
    let mut bytes = encode(&Message::Hello(Hello::new("x"))).unwrap();
    bytes.resize(MAX_MESSAGE_BYTES, b' ');
    assert!(decode(&bytes).is_ok());
    bytes.push(b' ');
    assert_eq!(decode(&bytes).unwrap_err().code, "api.message_too_large");
}

#[test]
fn every_text_and_list_has_a_limit_on_the_way_in_and_out() {
    let text = |length: usize| "a".repeat(length);
    let with_hello = |product: usize, count: usize, capability: usize| {
        let capabilities = vec![text(capability); count];
        Message::Hello(Hello { capabilities, ..Hello::new(text(product)) })
    };
    let with_subject = |subject| Message::Asking { subject };
    let id = |length| Subject::new(SubjectKind::User, text(length));
    for fits in [
        with_hello(MAX_TEXT_BYTES, MAX_CAPABILITIES, MAX_TEXT_BYTES),
        with_subject(id(MAX_TEXT_BYTES).on_behalf_of(text(MAX_TEXT_BYTES)).on_device(text(MAX_TEXT_BYTES))),
    ] {
        assert_eq!(decode(&encode(&fits).unwrap()), Ok(fits));
    }
    for over in [
        with_hello(MAX_TEXT_BYTES + 1, 0, 0),
        with_hello(1, MAX_CAPABILITIES + 1, 1),
        with_hello(1, 1, MAX_TEXT_BYTES + 1),
        with_hello(1, 1, 0),
        with_subject(id(MAX_TEXT_BYTES + 1)),
        with_subject(id(1).on_behalf_of(text(MAX_TEXT_BYTES + 1))),
        with_subject(id(1).on_device("")),
        with_subject(id(1).with_roles(["owner"])),
    ] {
        assert_eq!(encode(&over).unwrap_err().code, "api.invalid_message");
        let raw = serde_json::to_vec(&over).unwrap();
        assert!(decode(&raw).is_err(), "{over:?}");
    }
}

#[test]
fn a_request_and_a_refusal_have_limits_on_the_way_in_and_out() {
    let text = |length: usize| "a".repeat(length);
    let request = |operation_id: String, operation: String, subject| Message::Request {
        operation_id,
        operation,
        subject,
        epoch: u64::MAX,
        revision: u64::MAX,
    };
    let refused = |code: String, operation_id| Message::Refused { code, operation_id };
    let max = || text(MAX_TEXT_BYTES);
    let over = || text(MAX_TEXT_BYTES + 1);
    for fits in [request(max(), max(), Subject::user(max())), refused(max(), Some(max()))] {
        assert_eq!(decode(&encode(&fits).unwrap()), Ok(fits));
    }
    for over in [
        request(over(), text(1), Subject::user("ann")),
        request(text(1), over(), Subject::user("ann")),
        request(text(1), text(0), Subject::user("ann")),
        request(text(1), text(1), Subject::user(over())),
        request(text(1), text(1), Subject::user("ann").with_roles(["owner"])),
        refused(over(), None),
        refused(text(0), None),
        refused("Node.Timeout".into(), None),
        refused("node timeout".into(), None),
        refused(text(1), Some(over())),
    ] {
        assert_eq!(encode(&over).unwrap_err().code, "api.invalid_message");
        let raw = serde_json::to_vec(&over).unwrap();
        assert!(decode(&raw).is_err(), "{over:?}");
    }
}

#[test]
fn events_and_their_batches_have_limits_on_the_way_in_and_out() {
    let text = |length: usize| "a".repeat(length);
    let asked = |boot: Option<String>, after| Message::Events { subject: Subject::user("ann"), boot, after };
    let event = |seq| Event { seq, at: 0, source: "proxy".into(), kind: "module.stopped".into(), about: "".into() };
    let batch = |next, events| Message::EventBatch { boot: "b7f3".into(), next, lost: false, events };
    // The longest of everything, every byte that can be escaped being escaped.
    let longest = |seq| Event {
        seq,
        at: u64::MAX,
        source: "\"".repeat(MAX_TEXT_BYTES),
        kind: text(MAX_TEXT_BYTES),
        about: "\\".repeat(MAX_TEXT_BYTES),
    };
    let last = u64::MAX;
    let full = (0..MAX_EVENTS_PER_BATCH as u64).rev().map(|back| longest(last - back)).collect();
    let full = Message::EventBatch { boot: text(MAX_TEXT_BYTES), next: last, lost: false, events: full };
    for fits in [full, batch(0, vec![]), asked(None, None), asked(Some(text(MAX_TEXT_BYTES)), Some(last))] {
        assert_eq!(decode(&encode(&fits).unwrap()), Ok(fits));
    }
    let one = |change: fn(&mut Event)| {
        let mut changed = event(1);
        change(&mut changed);
        batch(1, vec![changed])
    };
    for over in [
        asked(None, Some(1)),
        asked(Some("b7f3".into()), None),
        asked(Some(text(MAX_TEXT_BYTES + 1)), Some(1)),
        asked(Some(text(0)), Some(1)),
        Message::Events { subject: Subject::user("ann").with_roles(["owner"]), boot: None, after: None },
        Message::EventBatch { boot: text(0), next: 0, lost: false, events: vec![] },
        batch(last, (1..=MAX_EVENTS_PER_BATCH as u64 + 1).map(event).collect()),
        batch(2, vec![event(2), event(1)]),
        batch(2, vec![event(1), event(1)]),
        batch(1, vec![event(2)]),
        one(|event| event.source.clear()),
        one(|event| event.source = "a".repeat(MAX_TEXT_BYTES + 1)),
        one(|event| event.kind.clear()),
        one(|event| event.kind = "Stopped now".into()),
        one(|event| event.about = "a".repeat(MAX_TEXT_BYTES + 1)),
        one(|event| event.about = "a\nb".into()),
    ] {
        assert_eq!(encode(&over).unwrap_err().code, "api.invalid_message");
        let raw = serde_json::to_vec(&over).unwrap();
        assert!(decode(&raw).is_err(), "{over:?}");
    }
}

#[test]
fn a_refusal_does_not_echo_what_the_peer_sent() {
    let error = decode(br#"{"type":"hunter2x"}"#).unwrap_err();
    assert!(!format!("{error:?}").contains("hunter2x"), "{error:?}");
}
