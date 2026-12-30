# porthmos-shell-risk

Tells what a shell command line may do, so an app can decide whether to ask a person first.

This is a heuristic for approval prompts, **not a security boundary**: someone who wants to hide what a command does can. It reads POSIX shell syntax only.

## What it offers

- `caution` names the danger in a line: removal, disk writes, power, lockout, wide changes, or a line whose effect cannot be read.
- `elevates` spots `sudo`, `doas`, `pkexec`, `su` and `runuser`.
- `is_read_only` recognises plain reports such as `df -h`, with an allow list of options for each program.
- `CommandRules` matches allow and deny patterns, deny first.
- `Config` changes which services count as your way in (ssh, firewall, network) and which commands switch user.

No dependencies. Needs Rust 1.89 or newer.

## Example

```rust
use porthmos_shell_risk::{Caution, Config, caution, is_read_only};

assert_eq!(caution("rm -rf /srv/data"), Some(Caution::Removes));
assert!(is_read_only("df -h"));

let mut config = Config::default();
config.guarded_units.push("wg-quick@wg0".into());
assert_eq!(config.caution("systemctl stop wg-quick@wg0"), Some(Caution::Lockout));
```

An approval gate built from all of these is in [`examples/gate.rs`](https://github.com/Tolmon/porthmos-common/blob/main/porthmos-shell-risk/examples/gate.rs).

## License

MIT OR Apache-2.0, at your option: see the `LICENSE-MIT` and `LICENSE-APACHE` files. Versions released earlier under MIT alone stay MIT; the dual licence covers new versions.
