use chrono::{DateTime, TimeZone, Utc};
use serde_json::{Value, json};

use super::*;

fn at() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap()
}

fn entry() -> Entry {
    let payload = json!({ "summary": "listed 4 services", "connection": "prod-web-1", "count": 4 });
    Entry::new(Actor::User, "list_services", Outcome::Ok).with_payload(payload)
}

fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

#[test]
fn a_sealed_record_chains_to_its_predecessor() {
    let first = seal(entry(), 0, at(), GENESIS).unwrap();
    let second = seal(entry(), 1, at(), &first.hash).unwrap();
    assert_eq!(first.prev, GENESIS);
    assert_eq!(second.prev, first.hash);
    assert!(is_hash(&first.hash));
    assert!(is_hash(&second.hash));
    assert_ne!(first.hash, second.hash);
}

#[test]
fn the_genesis_hash_is_sixty_four_zeros() {
    assert_eq!(GENESIS, "0".repeat(64));
}

#[test]
fn the_line_holds_the_core_and_the_payload_with_sorted_keys() {
    let record = seal(entry(), 0, at(), GENESIS).unwrap();
    let expected = format!(
        concat!(
            r#"{{"v":2,"seq":0,"time":"2026-01-02T03:04:05Z","actor":"user","action":"list_services","outcome":"ok","#,
            r#""payload":{{"connection":"prod-web-1","count":4,"summary":"listed 4 services"}},"prev":"{}","hash":"{}"}}"#,
        ),
        GENESIS, record.hash
    );
    assert_eq!(record.to_line(), expected);
    assert_eq!(crate::verify::read_record(expected.as_bytes()).unwrap(), record);
}

#[test]
fn an_entry_without_a_payload_writes_none() {
    let record = seal(Entry::new(Actor::System, "start", Outcome::Ok), 0, at(), GENESIS).unwrap();
    assert!(!record.to_line().contains("payload"));
    assert_eq!(crate::verify::read_record(record.to_line().as_bytes()).unwrap(), record);
}

#[test]
fn changing_any_field_changes_the_hash() {
    let base = seal(entry(), 0, at(), GENESIS).unwrap();
    let mut other = base.clone();
    other.payload["summary"] = json!("x");
    assert_ne!(record_hash(&other), base.hash);
    let mut other = base.clone();
    other.seq = 9;
    assert_ne!(record_hash(&other), base.hash);
    let mut other = base.clone();
    other.outcome = Outcome::Denied;
    assert_ne!(record_hash(&other), base.hash);
}

#[test]
fn every_text_is_checked_for_length_and_control_characters() {
    let long = "a".repeat(501);
    let sealed = |entry: Entry| seal(entry, 0, at(), GENESIS).map(|_| ());
    let with = |payload: Value| sealed(entry().with_payload(payload));
    for (bad, error) in [("a\nb", EntryError::ControlCharacter), (long.as_str(), EntryError::TextTooLong)] {
        assert_eq!(sealed(Entry::new(Actor::User, bad, Outcome::Ok)), Err(error));
        assert_eq!(sealed(Entry::new(Actor::Agent(bad.into()), "x", Outcome::Ok)), Err(error));
        assert_eq!(with(json!(bad)), Err(error));
        assert_eq!(with(json!({ "deep": [{ "er": bad }] })), Err(error));
        assert_eq!(with(json!({ bad: 1 })), Err(error));
    }
    assert!(with(json!("σ".repeat(500))).is_ok());
}

#[test]
fn a_payload_that_might_not_read_back_is_refused() {
    let with = |payload: Value| seal(entry().with_payload(payload), 0, at(), GENESIS).map(|_| ());
    assert_eq!(with(json!({ "ratio": 0.5 })), Err(EntryError::Fraction));
    let deep = (0..40).fold(json!(1), |inner, _| json!([inner]));
    assert_eq!(with(deep), Err(EntryError::TooDeep));
    assert_eq!(with(json!(vec!["a".repeat(500); 200])), Err(EntryError::TooLarge));
}

#[test]
fn actors_serialise_as_text_and_read_back() {
    for (actor, text) in
        [(Actor::User, "user"), (Actor::System, "system"), (Actor::Agent("diagnostics".into()), "agent:diagnostics")]
    {
        let record = seal(Entry { actor: actor.clone(), ..entry() }, 0, at(), GENESIS).unwrap();
        let line = serde_json::to_string(&record).unwrap();
        assert!(line.contains(&format!(r#""actor":"{text}""#)));
        let back: Record = serde_json::from_str(&line).unwrap();
        assert_eq!(back.actor, actor);
    }
}

#[test]
fn an_unknown_actor_text_is_refused() {
    let record = seal(entry(), 0, at(), GENESIS).unwrap();
    let line = serde_json::to_string(&record).unwrap().replace(r#""actor":"user""#, r#""actor":"robot""#);
    assert!(serde_json::from_str::<Record>(&line).is_err());
}

#[test]
fn outcomes_serialise_in_lower_case() {
    let cases = [
        (Outcome::Ok, "ok"),
        (Outcome::Failed, "failed"),
        (Outcome::Denied, "denied"),
        (Outcome::Cancelled, "cancelled"),
        (Outcome::Approved, "approved"),
        (Outcome::Declined, "declined"),
    ];
    for (outcome, text) in cases {
        assert_eq!(serde_json::to_string(&outcome).unwrap(), format!("\"{text}\""));
    }
}

#[test]
fn a_record_with_an_extra_field_is_refused() {
    let record = seal(entry(), 0, at(), GENESIS).unwrap();
    let line = serde_json::to_string(&record).unwrap().replacen("{", r#"{"extra":1,"#, 1);
    assert!(serde_json::from_str::<Record>(&line).is_err());
}

#[test]
fn the_time_keeps_whole_seconds_only() {
    let with_nanos = at() + chrono::Duration::nanoseconds(123_456_789);
    let record = seal(entry(), 0, with_nanos, GENESIS).unwrap();
    let line = serde_json::to_string(&record).unwrap();
    assert!(line.contains(r#""time":"2026-01-02T03:04:05Z""#));
}

#[test]
fn requested_outcome_round_trips_as_lowercase_text() {
    let record = seal(Entry { outcome: Outcome::Requested, ..entry() }, 0, at(), GENESIS).unwrap();
    let line = record.to_line();
    assert!(line.contains(r#""outcome":"requested""#));
    assert_eq!(crate::verify::read_record(line.as_bytes()).unwrap(), record);
}

#[test]
fn an_agent_without_a_role_is_refused_because_its_line_could_not_be_read_back() {
    let entry = Entry::new(Actor::Agent(String::new()), "probe", Outcome::Ok);
    assert_eq!(seal(entry, 0, chrono::Utc::now(), GENESIS), Err(EntryError::EmptyRole));
}
