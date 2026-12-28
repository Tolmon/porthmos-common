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
fn a_refusal_does_not_echo_what_the_peer_sent() {
    let error = decode(br#"{"type":"hunter2x"}"#).unwrap_err();
    assert!(!format!("{error:?}").contains("hunter2x"), "{error:?}");
}
