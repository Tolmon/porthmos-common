# porthmos-redact

Removes secrets from text before it leaves the machine: private keys, auth and cookie headers, passwords in URLs, `name=value` secrets and common token shapes. It can also withhold whole files by path.

It is pattern matching: it lowers the chance of a leak and cannot promise that none is left.

## Example

```rust
use porthmos_redact::{PathRules, Redactor, redact_text};

let redacted = redact_text("DB_PASSWORD=hunter2");
assert_eq!(redacted.text, "DB_PASSWORD=[REDACTED:secret_value]");

let redactor = Redactor::new().with_pattern("ticket", r"TCK-\d+")?;
assert_eq!(redactor.text("see TCK-1234").text, "see [REDACTED:ticket]");

assert!(PathRules::default().withheld("/home/me/.ssh/id_work"));
```

## License

MIT OR Apache-2.0, at your option: see the `LICENSE-MIT` and `LICENSE-APACHE` files. Versions released earlier under MIT alone stay MIT; the dual licence covers new versions.
