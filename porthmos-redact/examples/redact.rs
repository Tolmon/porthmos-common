//! Copies standard input to standard output without its secrets, and counts what was removed on standard error.
//!
//! `cargo run -p porthmos-redact --example redact < app.log`
//!
//! Input over `MAX_INPUT_BYTES`, or that is not text, is withheld whole.

use std::io::{Read, Write};

use porthmos_redact::{MAX_INPUT_BYTES, Redaction, redact_bytes};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut input = Vec::new();
    // One byte over the limit is enough to be told the input is too large.
    std::io::stdin().take(MAX_INPUT_BYTES as u64 + 1).read_to_end(&mut input)?;
    match redact_bytes(&input) {
        Redaction::Clean(clean) => {
            std::io::stdout().write_all(clean.text.as_bytes())?;
            for (kind, count) in clean.kinds {
                eprintln!("removed {count} {kind}");
            }
        }
        Redaction::Withheld(reason) => return Err(format!("withheld: {reason:?}").into()),
        _ => return Err("withheld".into()),
    }
    Ok(())
}
