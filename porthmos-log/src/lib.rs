use tracing_subscriber::EnvFilter;

/// Installs the one subscriber. Call it only from an app's `main`; libraries only emit events.
/// `RUST_LOG` wins; otherwise `default_filter` (such as `"info"`) applies.
/// Returns false if a subscriber was already installed.
pub fn init(default_filter: &str) -> bool {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_filter));
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).try_init().is_ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn second_init_is_refused() {
        super::init("info");
        assert!(!super::init("info"));
    }
}
