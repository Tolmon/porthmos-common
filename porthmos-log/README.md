# porthmos-log

The one logging setup for Porthmos apps, on [`tracing`](https://docs.rs/tracing).

- Libraries only emit events (`tracing::warn!` and so on) and do not depend on this crate.
- An app's `main` calls `porthmos_log::init("info")` once. Lines go to stderr; a non-empty `RUST_LOG` replaces the default filter.
- Levels: `error` is a failure the user sees, `warn` one that was recovered from, `info` start, stop and job done, `debug` and `trace` are off by default.
- Put values in fields (`tracing::warn!(code = %error.code, "…")`). Never log secrets, passwords, keys or file contents: nothing is redacted on the way out.

## License

MIT OR Apache-2.0, at your option: see the `LICENSE-MIT` and `LICENSE-APACHE` files. Versions released earlier under MIT alone stay MIT; the dual licence covers new versions.
