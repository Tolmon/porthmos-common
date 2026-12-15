use super::*;

fn full() -> Error {
    Error::new("connection.refused").cause("os error 111").affects("server web-1").fix("connection.check_host")
}

#[test]
fn four_parts_round_trip_through_json() {
    let json = serde_json::to_string(&full()).unwrap();
    assert_eq!(serde_json::from_str::<Error>(&json).unwrap(), full());
}

#[test]
fn four_parts_round_trip_through_a_wrapping_error() {
    // The shape ExecError will take: a typed error that converts into and from Error without loss.
    struct Wrapped(Error);
    impl From<Error> for Wrapped {
        fn from(e: Error) -> Self {
            Wrapped(e)
        }
    }
    impl From<Wrapped> for Error {
        fn from(w: Wrapped) -> Self {
            w.0
        }
    }
    assert_eq!(Error::from(Wrapped::from(full())), full());
}

#[test]
fn optional_parts_stay_empty() {
    let e = Error::new("tunnel.closed");
    assert_eq!((e.cause, e.affects.as_str(), e.fix), (None, "", None));
}

#[test]
fn display_names_code_target_and_cause() {
    assert_eq!(full().to_string(), "connection.refused (server web-1): os error 111");
    assert_eq!(Error::new("x.y").to_string(), "x.y");
}

#[test]
fn warn_emits_without_a_subscriber() {
    full().warn();
}

#[test]
fn the_released_wire_shape_still_deserialises() {
    // A released fixture is never edited; a new shape gets a new file beside it.
    let json = include_str!("../fixtures/v1.json");
    assert_eq!(serde_json::from_str::<Error>(json).unwrap(), full());
}
