//! The `node` blueprints' own commands, run by `sh` with real signatures by a key made here and stand-ins for
//! the commands that would reach the network or change the system.
#![cfg(target_os = "linux")]

use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

use porthmos_blueprint::{Blueprint, NODE, NODE_REMOVE, Step};

/// The release key's base64, as the blueprint writes it behind the fixed header of an Ed25519 key.
const KEY: &str = "MCowBQYDK2VwAyEATmaQh9bUDCWVWseAmj/o7R0lMySIZVLspnTXEwD2l84=";

const FAKES: &[(&str, &str)] = &[
    ("curl", r#"while [ "$1" != -o ]; do shift; done; cp "$FAKE/release/${3##*/}" "$2""#),
    (
        "dpkg-query",
        r#"[ -f "$FAKE/installed" ] || exit 1; case $2 in *Status*) printf installed ;; *) cat "$FAKE/installed" ;; esac"#,
    ),
    (
        "dpkg",
        r#"[ "$1" = --print-architecture ] && { echo arm64; exit; }
[ "$2" = "$4" ] && { [ "$3" = ge ]; exit; }
low=$(printf '%s\n' "$2" "$4" | sort -V | head -n 1)
case $3 in ge) [ "$low" = "$4" ] ;; gt) [ "$low" = "$4" ] ;; esac"#,
    ),
    ("dpkg-deb", r#"case $3 in Package) echo porthmos-node ;; Version) cat "$2" ;; esac"#),
    ("apt-get", r#"echo "$*" >> "$FAKE/apt""#),
    (
        "systemctl",
        r#"case $1 in
list-unit-files) echo "porthmos-module-logs.socket enabled enabled" ;;
show) cat "$FAKE/restarts" 2>/dev/null || echo 0 ;;
is-active) ! grep -qx "${3%.service}" "$FAKE/down" 2>/dev/null ;;
esac"#,
    ),
    ("sleep", r#"[ ! -f "$FAKE/crashing" ] || echo 1 >> "$FAKE/restarts""#),
    ("uname", "echo 6.12.0-amd64"),
];

fn sh(dir: &Path, script: &str) -> (bool, String) {
    let path = format!("{}:{}", dir.join("bin").display(), std::env::var("PATH").unwrap());
    let output = Command::new("sh").args(["-c", script]).env("PATH", path).env("FAKE", dir).output().unwrap();
    (output.status.success(), String::from_utf8_lossy(&output.stderr).into_owned())
}

struct Server {
    dir: std::path::PathBuf,
    step: Step,
    public: String,
}

impl Server {
    /// A server of its own with a release of `version`, signed.
    fn new(name: &str, version: &str) -> Server {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("node-{name}"));
        _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::create_dir_all(dir.join("release")).unwrap();
        for (command, body) in FAKES {
            let file = dir.join("bin").join(command);
            fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let (made, _) = sh(
            &dir,
            "openssl genpkey -algorithm ed25519 -out \"$FAKE/key\" && \
             openssl pkey -in \"$FAKE/key\" -pubout -out \"$FAKE/pub\"",
        );
        assert!(made);
        let public = fs::read_to_string(dir.join("pub")).unwrap().lines().nth(1).unwrap().to_owned();
        let step = Blueprint::parse(NODE).unwrap().steps()[1].clone();
        assert!(step.action.contains(KEY) && step.check.contains(KEY));
        let server = Server { dir, step, public };
        server.publish(version, "node", "2999-01-01T00:00:00Z");
        server
    }

    fn file(&self, name: &str) -> std::path::PathBuf {
        self.dir.join("release").join(name)
    }

    fn publish(&self, version: &str, product: &str, expires: &str) {
        let manifest = format!(
            "{{\n  \"version\": \"{version}\",\n  \"product\": \"{product}\",\n  \"expires\": \"{expires}\",\n  \
             \"targets\": {{}}\n}}"
        );
        fs::write(self.file("latest.json"), manifest).unwrap();
        // The stand-in for a package holds only its version.
        fs::write(self.file("porthmos-node_arm64.deb"), format!("{version}-1\n")).unwrap();
        let (summed, _) = sh(&self.dir, "cd \"$FAKE/release\" && sha256sum porthmos-node_arm64.deb > SHA256SUMS");
        assert!(summed);
        self.sign("latest.json");
        self.sign("SHA256SUMS");
    }

    fn sign(&self, name: &str) {
        let (signed, _) = sh(
            &self.dir,
            &format!(
                "cd \"$FAKE/release\" && openssl pkeyutl -sign -inkey ../key -rawin -in {name} | base64 -w0 > {name}.sig"
            ),
        );
        assert!(signed);
    }

    fn run(&self, script: &str) -> (bool, String) {
        sh(&self.dir, &script.replace(KEY, &self.public))
    }

    fn installed(&self, version: &str) {
        fs::write(self.dir.join("installed"), format!("{version}-1")).unwrap();
    }

    /// The action fails, says why, and apt is never asked for anything.
    fn refuses(&self, why: &str) {
        let (done, said) = self.run(&self.step.action);
        assert!(!done && said.contains(why), "{said}");
        assert!(!self.dir.join("apt").exists(), "apt ran: {why}");
    }
}

#[test]
fn a_signed_release_is_installed_and_later_updated() {
    let server = Server::new("install", "0.1.0");
    assert!(!server.run(&server.step.check).0);
    let (done, said) = server.run(&server.step.action);
    assert!(done, "{said}");
    assert!(fs::read_to_string(server.dir.join("apt")).unwrap().contains("porthmos-node_arm64.deb"));
    server.installed("0.1.0");
    assert!(server.run(&server.step.check).0);
    server.publish("0.10.0", "node", "2999-01-01T00:00:00Z");
    assert!(!server.run(&server.step.check).0);
    let (done, said) = server.run(&server.step.action);
    assert!(done, "{said}");
}

#[test]
fn a_module_that_is_down_or_keeps_restarting_fails_the_step() {
    let server = Server::new("health", "0.1.0");
    server.installed("0.1.0");
    assert!(server.run(&server.step.check).0);
    let (healthy, said) = server.run(&server.step.verify);
    assert!(healthy, "{said}");

    fs::write(server.dir.join("down"), "porthmos-module-logs\n").unwrap();
    assert!(!server.run(&server.step.check).0);
    let (healthy, said) = server.run(&server.step.verify);
    assert!(!healthy && said.contains("Not running: porthmos-module-logs.service"), "{said}");

    // Up each time it is asked, but not the same process.
    fs::remove_file(server.dir.join("down")).unwrap();
    fs::write(server.dir.join("crashing"), "").unwrap();
    let (healthy, said) = server.run(&server.step.verify);
    assert!(!healthy && said.contains("keeps restarting"), "{said}");
}

#[test]
fn an_older_release_is_never_installed_over_a_newer_one() {
    let server = Server::new("downgrade", "0.1.0");
    server.installed("0.2.0");
    assert!(server.run(&server.step.check).0);
    server.refuses("is newer than the latest release");
}

#[test]
fn a_failed_verification_installs_nothing() {
    let server = Server::new("manifest", "0.1.0");
    fs::write(server.file("latest.json"), "{}").unwrap();
    server.refuses("signature is wrong");

    let server = Server::new("sums", "0.1.0");
    fs::write(server.file("SHA256SUMS"), "0  porthmos-node_arm64.deb\n").unwrap();
    server.refuses("checksums could not be downloaded, or their signature is wrong");

    let server = Server::new("package", "0.1.0");
    fs::write(server.file("porthmos-node_arm64.deb"), "0.1.0-2\n").unwrap();
    server.refuses("does not match its signed checksum");

    // Signed, so the name in the manifest is what stops another product's or an old release.
    let server = Server::new("product", "0.1.0");
    server.publish("0.1.0", "gui", "2999-01-01T00:00:00Z");
    server.refuses("not the Node's");
    server.publish("0.1.0", "node", "2000-01-01T00:00:00Z");
    server.refuses("expired");

    // Another key, such as an attacker's: the blueprint's own is left in place.
    let server = Server::new("key", "0.1.0");
    let (done, said) = sh(&server.dir, &server.step.action);
    assert!(!done && said.contains("signature is wrong"), "{said}");
    assert!(!server.dir.join("apt").exists());
}

#[test]
fn removing_keeps_the_data_and_does_nothing_when_the_node_is_gone() {
    let server = Server::new("remove", "0.1.0");
    let step = Blueprint::parse(NODE_REMOVE).unwrap().steps()[0].clone();
    assert!(server.run(&step.check).0);
    server.installed("0.1.0");
    assert!(!server.run(&step.check).0);
    assert!(server.run(&step.action).0);
    let apt = fs::read_to_string(server.dir.join("apt")).unwrap();
    assert!(apt.starts_with("remove ") && !apt.contains("purge"), "{apt}");
}
