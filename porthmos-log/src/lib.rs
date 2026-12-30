//! The one logging setup: libraries emit [`tracing`](https://docs.rs/tracing) events, and only an app's
//! `main` installs a subscriber.

use std::io::IsTerminal;

use tracing_subscriber::EnvFilter;

/// Installs the process's subscriber, writing text lines to stderr (under systemd, the journal).
///
/// A non-empty `RUST_LOG` wins; otherwise `default_filter` (such as `"info"`) applies. Nothing is redacted
/// here: never put a secret in an event. Returns false if a logger was already installed.
pub fn init(default_filter: &str) -> bool {
    tracing_subscriber::fmt()
        .with_env_filter(filter(std::env::var("RUST_LOG").ok(), default_filter))
        .with_writer(std::io::stderr)
        // Colour codes are noise in the journal and in redirected output.
        .with_ansi(std::io::stderr().is_terminal())
        .try_init()
        .is_ok()
}

fn filter(rust_log: Option<String>, default_filter: &str) -> EnvFilter {
    let rust_log = rust_log.filter(|directives| !directives.trim().is_empty());
    EnvFilter::new(rust_log.as_deref().unwrap_or(default_filter))
}

#[cfg(test)]
mod tests {
    use super::{filter, init};

    #[test]
    fn rust_log_wins_unless_it_is_empty() {
        assert_eq!(filter(None, "info").to_string(), "info");
        assert_eq!(filter(Some(" ".into()), "info").to_string(), "info");
        assert_eq!(filter(Some("debug".into()), "info").to_string(), "debug");
    }

    #[test]
    fn second_init_is_refused() {
        assert!(init("info"));
        assert!(!init("info"));
    }
}
