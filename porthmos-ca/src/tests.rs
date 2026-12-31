use std::{
    fs,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use ssh_key::{Algorithm, Certificate, HashAlg, LineEnding, PrivateKey, getrandom::SysRng, rand_core::UnwrapErr};
use tempfile::TempDir;

use super::*;

fn device_key() -> String {
    PrivateKey::random(&mut UnwrapErr(SysRng), Algorithm::Ed25519).unwrap().public_key().to_openssh().unwrap()
}

fn request(public_key: &str) -> Request<'_> {
    Request {
        public_key,
        user: "anna",
        device: "laptop",
        roles: &["operator"],
        lifetime: DEFAULT_LIFETIME,
        extensions: Extensions::default(),
    }
}

fn ca() -> (TempDir, CaKey) {
    let dir = tempfile::tempdir().unwrap();
    let ca = CaKey::create(&dir.path().join("ca"), "correct horse").unwrap();
    (dir, ca)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

#[test]
fn signs_what_was_asked_and_nothing_more() {
    let (_dir, ca) = ca();
    let device = device_key();
    let before = now();
    let issued = ca.sign(&request(&device)).unwrap();
    let after = now();

    let cert = Certificate::from_openssh(&issued.certificate).unwrap();
    assert_eq!(cert.key_id(), "user:anna/laptop");
    assert_eq!(cert.valid_principals(), ["porthmos-role:operator", "porthmos-user:anna"]);
    assert_eq!((cert.serial(), issued.serial), (1, 1));
    assert!(cert.extensions().is_empty() && cert.critical_options().is_empty());
    assert!((before - 300..=after - 300).contains(&cert.valid_after()));
    assert!((before + 8 * 3600..=after + 8 * 3600).contains(&cert.valid_before()));
    assert_eq!(issued.expires, UNIX_EPOCH + Duration::from_secs(cert.valid_before()));
    let fingerprint = ssh_key::PublicKey::from_openssh(&ca.public_key().unwrap()).unwrap().fingerprint(HashAlg::Sha256);
    cert.validate_at(before, [&fingerprint]).unwrap();
    assert!(cert.validate_at(cert.valid_before(), [&fingerprint]).is_err());
}

#[test]
fn adds_only_the_requested_extensions() {
    let (_dir, ca) = ca();
    let device = device_key();
    let mut wanted = request(&device);
    wanted.extensions = Extensions { pty: true, port_forwarding: true, agent_forwarding: false };
    let cert = Certificate::from_openssh(&ca.sign(&wanted).unwrap().certificate).unwrap();
    let names: Vec<_> = cert.extensions().keys().map(String::as_str).collect();
    assert_eq!(names, ["permit-port-forwarding", "permit-pty"]);
}

#[test]
fn refuses_requests_that_break_a_rule_without_using_a_serial() {
    let (_dir, ca) = ca();
    let device = device_key();
    let good = request(&device);

    for lifetime in [Duration::ZERO, MAX_LIFETIME + Duration::from_secs(1)] {
        assert!(matches!(ca.sign(&Request { lifetime, ..good }), Err(CaError::Lifetime)));
    }
    for roles in [&[][..], &["Operator"], &["a,b"], &[""], &["operator", "x y"]] {
        assert!(matches!(ca.sign(&Request { roles, ..good }), Err(CaError::Role)));
    }
    for name in ["", "a/b", "a\nb"] {
        assert!(matches!(ca.sign(&Request { user: name, ..good }), Err(CaError::Name)));
        assert!(matches!(ca.sign(&Request { device: name, ..good }), Err(CaError::Name)));
    }
    let own = ca.public_key().unwrap();
    assert!(matches!(ca.sign(&Request { public_key: &own, ..good }), Err(CaError::SubjectKey)));
    let cert = ca.sign(&Request { lifetime: MAX_LIFETIME, ..good }).unwrap();
    assert_eq!(cert.serial, 1);
    assert!(ca.sign(&Request { public_key: &cert.certificate, ..good }).is_err());
}

#[test]
fn serials_keep_counting_after_reopening_and_stop_without_the_counter() {
    let (dir, ca) = ca();
    let path = dir.path().join("ca");
    let device = device_key();
    assert_eq!(ca.sign(&request(&device)).unwrap().serial, 1);
    let ca = CaKey::open(&path, "correct horse").unwrap();
    assert_eq!(ca.sign(&request(&device)).unwrap().serial, 2);

    let serial = dir.path().join("ca.serial");
    for broken in ["", "x", "18446744073709551615"] {
        fs::write(&serial, broken).unwrap();
        assert!(matches!(ca.sign(&request(&device)), Err(CaError::Serial)));
    }
    fs::remove_file(&serial).unwrap();
    assert!(matches!(ca.sign(&request(&device)), Err(CaError::Serial)));
}

#[test]
fn stores_the_key_encrypted_and_never_replaces_it() {
    let (dir, ca) = ca();
    let path = dir.path().join("ca");
    let stored = fs::read_to_string(&path).unwrap();
    assert!(PrivateKey::from_openssh(&stored).unwrap().is_encrypted());
    assert!(CaKey::create(&path, "other").is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), stored);
    assert!(CaKey::open(&path, "wrong").is_err());
    assert!(matches!(CaKey::create(&dir.path().join("b"), ""), Err(CaError::EmptyPassphrase)));
    assert!(!dir.path().join("b").exists());
    drop(ca);

    // A counter left over from an earlier CA: no new key is left behind.
    fs::write(dir.path().join("c.serial"), "7").unwrap();
    assert!(CaKey::create(&dir.path().join("c"), "pass").is_err());
    assert!(!dir.path().join("c").exists());
}

#[cfg(unix)]
#[test]
fn refuses_a_key_file_that_is_open_or_unencrypted() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, _ca) = ca();
    let path = dir.path().join("ca");
    let mode = |mode| fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    mode(0o640);
    assert!(matches!(CaKey::open(&path, "correct horse"), Err(CaError::KeyPermissions)));
    mode(0o600);
    let plain = PrivateKey::random(&mut UnwrapErr(SysRng), Algorithm::Ed25519).unwrap();
    fs::write(&path, plain.to_openssh(LineEnding::LF).unwrap().as_bytes()).unwrap();
    assert!(matches!(CaKey::open(&path, "correct horse"), Err(CaError::UnsafeKey)));
}

#[test]
fn a_relative_path_keeps_working_after_the_working_directory_changes() {
    // Process-wide, but every other test here uses absolute paths.
    let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let before = std::env::current_dir().unwrap();
    let device = device_key();
    let enter = |dir: &TempDir| std::env::set_current_dir(dir.path()).unwrap();

    enter(&first);
    let created = CaKey::create("ca".as_ref(), "correct horse").unwrap();
    let opened = CaKey::open("ca".as_ref(), "correct horse").unwrap();
    enter(&second);
    let serials = [created, opened].map(|ca| ca.sign(&request(&device)).map(|issued| issued.serial));
    std::env::set_current_dir(before).unwrap();

    assert!(matches!(serials, [Ok(1), Ok(2)]), "{serials:?}");
}

/// Fails to compile if the `zeroize` feature in Cargo.toml is lost.
const _: fn() = || {
    fn wiped_on_drop<T: zeroize::ZeroizeOnDrop>() {}
    wiped_on_drop::<ed25519_dalek::SigningKey>();
};
