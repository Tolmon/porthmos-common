# porthmos-common

| Crate | What it does |
| --- | --- |
| [`porthmos-api`](porthmos-api/README.md) | The messages between a Porthmos Node and its clients, with their own wire version. Not published. |
| [`porthmos-audit`](porthmos-audit/README.md) | An append-only audit log: one JSON record per line, each chained to the one before with SHA-256. |
| [`porthmos-blueprint`](porthmos-blueprint/README.md) | Steps that check, change and verify a Debian or Ubuntu server, run through `Exec`. Not published. |
| [`porthmos-ca`](porthmos-ca/README.md) | Signs short-lived SSH user certificates with an encrypted CA key. Not published. |
| [`porthmos-error`](porthmos-error/README.md) | One serializable error shape: a stable string code, cause, affected item and suggested fix. |
| [`porthmos-exec`](porthmos-exec/README.md) | The `Exec` trait runs a command with the privilege it needs. |
| [`porthmos-log`](porthmos-log/README.md) | The one logging setup for an app's `main`, on `tracing`. Not published. |
| [`porthmos-ops`](porthmos-ops/README.md) | A permission model: who is asking (`Subject`), what for (`Operation`), and what is allowed (`Policy`, `Grants`). |
| [`porthmos-redact`](porthmos-redact/README.md) | Removes secrets from text before it leaves the machine: private keys, auth and cookie headers, passwords in URLs, `name=value` secrets and common token shapes. |
| [`porthmos-shell-risk`](porthmos-shell-risk/README.md) | Tells what a shell command line may do, so an app can decide whether to ask a person first. |

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option. Versions released earlier under MIT alone stay MIT; the dual licence covers new versions.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
