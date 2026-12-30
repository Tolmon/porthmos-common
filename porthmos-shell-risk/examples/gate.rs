//! Says whether a command line could run without asking.
//!
//! `cargo run -p porthmos-shell-risk --example gate -- 'df -h | head'`

use porthmos_shell_risk::{CommandRules, Ruling, caution, elevates, is_read_only};

fn main() {
    let command = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    let rules = CommandRules { allow: vec!["git status *".into()], deny: vec!["mkfs*".into()] };
    match rules.judge(&command) {
        Ruling::Denied => println!("deny"),
        _ if elevates(&command) => println!("ask: runs as another user"),
        Ruling::Allowed => println!("run: allowed by a rule"),
        Ruling::Unlisted => match caution(&command) {
            Some(danger) => println!("ask: {danger:?}"),
            None if is_read_only(&command) => println!("run: read-only"),
            None => println!("ask: not known"),
        },
    }
}
