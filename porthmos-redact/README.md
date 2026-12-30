# porthmos-redact

Removes secrets from text before it leaves the machine: private keys, auth and cookie headers, passwords in URLs, `name=value` secrets and common token shapes. It can also withhold whole files by path.

It is pattern matching: it lowers the chance of a leak and cannot promise that none is left.

## What it finds

| Placeholder | What is removed |
| --- | --- |
| `private_key` | PEM private key blocks |
| `auth_header` | `Authorization`, `Proxy-Authorization`, `Cookie` and `Set-Cookie` values |
| `url_password` | the password in `scheme://user:password@host` |
| `secret_value` | the value in `name=value` or `name: value` when the name suggests a secret (`password`, `token`, `api_key`, ...) |
| `aws_key`, `github_token`, `gitlab_token`, `npm_token`, `slack_token`, `google_key`, `jwt` | these token shapes |
| `sk_key` | `sk-` API keys, as used by OpenAI and Anthropic |
| `stripe_key` | Stripe live keys |
| `azure_key` | account keys, shared access keys and SAS signatures in Azure connection strings and URLs |

- `redact_prose` is for text a person typed: it leaves `token: words` alone unless the value looks like a secret.
- `Redactor` switches patterns off (`without`) and adds your own (`with_pattern`).
- `redact_bytes` and `redact_file` withhold input over `MAX_INPUT_BYTES` (4 MiB) or that is not text. `redact_text` and `redact_prose` have no limit, so cap untrusted input yourself.
- `PathRules` withholds files such as `.env`, `*.pem`, `*.key`, `credentials`, `shadow` and private keys under `.ssh`, plus your own globs.

Needs Rust 1.89 or newer.

## Example

```rust
use porthmos_redact::{PathRules, Redactor, redact_text};

let redacted = redact_text("DB_PASSWORD=hunter2");
assert_eq!(redacted.text, "DB_PASSWORD=[REDACTED:secret_value]");

let redactor = Redactor::new().with_pattern("ticket", r"TCK-\d+")?;
assert_eq!(redactor.text("see TCK-1234").text, "see [REDACTED:ticket]");

assert!(PathRules::default().withheld("/home/me/.ssh/id_work"));
```

A filter from standard input to standard output is in [`examples/redact.rs`](https://github.com/Tolmon/porthmos-common/blob/main/porthmos-redact/examples/redact.rs).

## License

MIT OR Apache-2.0, at your option: see the `LICENSE-MIT` and `LICENSE-APACHE` files. Versions released earlier under MIT alone stay MIT; the dual licence covers new versions.
