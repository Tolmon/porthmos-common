# porthmos-ca

Signs short-lived OpenSSH user certificates with an Ed25519 CA key kept in a passphrase-encrypted
file. Servers check them with plain `sshd`; nothing of ours runs there. Signing is done by the
[`ssh-key`](https://crates.io/crates/ssh-key) crate.

```no_run
use porthmos_ca::{CaKey, DEFAULT_LIFETIME, Extensions, Request};
# fn main() -> Result<(), porthmos_ca::CaError> {
# let (passphrase, device_public_key) = ("", "");
let ca = CaKey::open(std::path::Path::new("porthmos_ca"), passphrase)?;
let issued = ca.sign(&Request {
    public_key: device_public_key,
    user: "anna",
    device: "laptop",
    roles: &["operator"],
    lifetime: DEFAULT_LIFETIME,
    extensions: Extensions { pty: true, ..Extensions::default() },
})?;
# Ok(())
# }
```

## Rules it enforces

- 8 hours by default (`DEFAULT_LIFETIME`), never more than 24. Validity starts 5 minutes early.
- Principals are the roles, as `porthmos-role:<role>` (at least one), and the user, as `porthmos-user:<user>`.
  An account's principals file should list users: a listed role lets everyone with that role log in as that account.
- Key id `user:<user>/<device>`; a new serial for every certificate, counted in `<key>.serial`.
- No extension (terminal, port or agent forwarding) unless asked for. Never X11.
- Only Ed25519 public keys are certified. The CA key file must be encrypted and, on Unix, private
  to its owner. On Windows the folder's permissions are what protects it.

## What it does not do

- **Revocation.** It writes no revocation list: the `ssh-ca` blueprint builds one on each server from serial
  numbers. A session already open stays open.
- **Guard the serial counter.** Restoring an older `<key>.serial`, or copying the CA to another
  machine, repeats serials.
- **Set up servers.** A server needs `TrustedUserCAKeys` and an `AuthorizedPrincipalsFile`, and
  must keep an ordinary recovery key in `authorized_keys`, stored offline.

## Test against a real sshd

```sh
cargo test -p porthmos-ca --test sshd -- --ignored   # needs Docker
PORTHMOS_SSHD_IMAGE=ubuntu:26.04 cargo test -p porthmos-ca --test sshd -- --ignored
```
