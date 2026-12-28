# porthmos-shell-risk

Tells what a shell command line may do, so an app can decide whether to ask a person first.

This is a heuristic for approval prompts, **not a security boundary**: someone who wants to hide what a command does can. It reads POSIX shell syntax only.

## Example

```rust
use porthmos_shell_risk::{Caution, caution, is_read_only};

assert_eq!(caution("rm -rf /srv/data"), Some(Caution::Removes));
assert!(is_read_only("df -h"));
```

## License

MIT OR Apache-2.0, at your option: see the `LICENSE-MIT` and `LICENSE-APACHE` files. Versions released earlier under MIT alone stay MIT; the dual licence covers new versions.
