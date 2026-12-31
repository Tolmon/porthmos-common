//! Certificates against a real `sshd` in a throwaway Docker container. Client and server both run
//! inside it, so the host's SSH setup is never read or changed. No port is published.
//!
//! `cargo test -p porthmos-ca --test sshd -- --ignored`, with `PORTHMOS_SSHD_IMAGE` to pick the
//! image (default `debian:13`).

use std::{
    io::Write,
    process::{Command, Output, Stdio},
    thread::sleep,
    time::{Duration, SystemTime},
};

use porthmos_ca::{CaKey, DEFAULT_LIFETIME, Extensions, Request};
use ssh_key::{Algorithm, LineEnding, PrivateKey, getrandom::SysRng, rand_core::UnwrapErr};

struct Container(String);

impl Drop for Container {
    fn drop(&mut self) {
        let _ = Command::new("docker").args(["rm", "-f", &self.0]).output();
    }
}

impl Container {
    fn start(image: &str) -> Self {
        let out = Command::new("docker").args(["run", "-d", "--rm", image, "sleep", "600"]).output().expect("docker");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        Self(String::from_utf8(out.stdout).unwrap().trim().to_owned())
    }

    fn run(&self, script: &str, stdin: &str) -> Output {
        let mut child = Command::new("docker")
            .args(["exec", "-i", &self.0, "sh", "-ec", script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("docker");
        child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        child.wait_with_output().unwrap()
    }

    fn ok(&self, script: &str, stdin: &str) {
        let out = self.run(script, stdin);
        assert!(out.status.success(), "{script}: {}", String::from_utf8_lossy(&out.stderr));
    }

    fn put(&self, path: &str, contents: &str) {
        self.ok(&format!("umask 077; cat > {path}"), contents);
    }

    /// Logs in as `deploy` with `key` (and `<key>-cert.pub` when present).
    fn login(&self, key: &str, options: &str) -> Output {
        self.run(
            &format!(
                "ssh -F none -i /c/{key} -o IdentitiesOnly=yes -o BatchMode=yes \
                 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null {options} \
                 deploy@127.0.0.1 echo in"
            ),
            "",
        )
    }
}

fn key_pair() -> (String, String) {
    let key = PrivateKey::random(&mut UnwrapErr(SysRng), Algorithm::Ed25519).unwrap();
    (key.to_openssh(LineEnding::LF).unwrap().to_string(), key.public_key().to_openssh().unwrap())
}

#[test]
#[ignore = "needs Docker and network access for apt"]
fn sshd_accepts_a_certificate_until_it_expires() {
    let image = std::env::var("PORTHMOS_SSHD_IMAGE").unwrap_or_else(|_| "debian:13".into());
    let server = Container::start(&image);
    server.ok(
        "apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -qq -y \
         --no-install-recommends openssh-server openssh-client >/dev/null",
        "",
    );

    let dir = tempfile::tempdir().unwrap();
    let ca = CaKey::create(&dir.path().join("ca"), "test passphrase").unwrap();
    let other = CaKey::create(&dir.path().join("other"), "test passphrase").unwrap();
    let (private, public) = key_pair();
    let (recovery_private, recovery_public) = key_pair();

    server.ok(
        "useradd -m -s /bin/sh deploy; usermod -p '*' deploy; mkdir -p /c /run/sshd \
         /etc/ssh/porthmos/principals /home/deploy/.ssh; chmod 700 /c",
        "",
    );
    server.put("/etc/ssh/porthmos/ca.pub", &format!("{}\n", ca.public_key().unwrap()));
    server.put("/etc/ssh/porthmos/principals/deploy", "porthmos-user:anna\n");
    server.put("/home/deploy/.ssh/authorized_keys", &format!("{recovery_public}\n"));
    server.put("/c/recovery", &recovery_private);
    server.put(
        "/etc/ssh/sshd_config.d/porthmos.conf",
        "TrustedUserCAKeys /etc/ssh/porthmos/ca.pub\n\
         AuthorizedPrincipalsFile /etc/ssh/porthmos/principals/%u\n\
         PasswordAuthentication no\n\
         PerSourcePenalties no\n",
    );
    server.ok(
        "chown -R deploy /home/deploy/.ssh; chmod 644 /etc/ssh/porthmos/ca.pub \
         /etc/ssh/porthmos/principals/deploy; ssh-keygen -A >/dev/null; /usr/sbin/sshd",
        "",
    );

    let request = Request {
        public_key: &public,
        user: "anna",
        device: "laptop",
        roles: &["operator"],
        lifetime: DEFAULT_LIFETIME,
        extensions: Extensions::default(),
    };
    let install = |name: &str, certificate: &str| {
        server.put(&format!("/c/{name}"), &private);
        server.put(&format!("/c/{name}-cert.pub"), &format!("{certificate}\n"));
    };
    let accepted = |name: &str, options: &str| {
        let out = server.login(name, options);
        assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
        out
    };
    let refused = |name: &str| {
        let out = server.login(name, "");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("Permission denied"), "{name}: {stderr}");
    };

    // Without a certificate the device key is nobody.
    server.put("/c/bare", &private);
    refused("bare");

    install("good", &ca.sign(&request).unwrap().certificate);
    accepted("good", "");

    // No extensions asked for, so no terminal and no tunnel.
    let out = server.login("good", "-tt");
    assert!(String::from_utf8_lossy(&out.stderr).contains("PTY allocation request failed"));
    let out = server.login("good", "-o ExitOnForwardFailure=yes -R 0:127.0.0.1:22");
    assert!(!out.status.success());

    let mut interactive = request;
    interactive.extensions = Extensions { pty: true, port_forwarding: true, agent_forwarding: true };
    install("full", &ca.sign(&interactive).unwrap().certificate);
    let out = accepted("full", "-tt -o ExitOnForwardFailure=yes -R 0:127.0.0.1:22");
    assert!(!String::from_utf8_lossy(&out.stderr).contains("PTY allocation request failed"));

    // Bob has anna's role, and anna's account still refuses him.
    let bob = Request { user: "bob", ..request };
    install("bob", &ca.sign(&bob).unwrap().certificate);
    refused("bob");

    install("stranger", &other.sign(&request).unwrap().certificate);
    refused("stranger");

    let short = Request { lifetime: Duration::from_secs(15), ..request };
    let issued = ca.sign(&short).unwrap();
    install("short", &issued.certificate);
    accepted("short", "");
    if let Ok(left) = issued.expires.duration_since(SystemTime::now()) {
        sleep(left + Duration::from_secs(2));
    }
    refused("short");

    // Certificates are added to key login: the recovery key still opens the server.
    accepted("recovery", "");
}
