use super::super::lex::{self, Segment, Word};
use super::super::{MAX_COMMAND_BYTES, MAX_SEGMENT_WORDS, is_assignment};

// What one program may be given. Everything not listed is refused: an option that writes, runs a program or
// reads a named file must never appear here. Long options match whole, since programs accept abbreviations.
struct Program {
    name: &'static str,
    // Short options without a value; they may be bundled.
    switches: &'static str,
    // Short options whose value follows, attached or as the next word.
    valued: &'static str,
    // Long options; a trailing `=` means the option is only accepted as `--name=value`.
    long: &'static [&'static str],
    operands: Operands,
}

#[derive(Clone, Copy)]
enum Operands {
    None,
    Any,
}

use Operands::{Any, None as Nothing};

const fn program(
    name: &'static str, switches: &'static str, valued: &'static str, long: &'static [&'static str], operands: Operands,
) -> Program {
    Program { name, switches, valued, long, operands }
}

// Commands that only report the state of the machine. Ones that show the contents of files or logs
// (cat, tail, grep on files, journalctl) are left out, so reading those still asks.
#[rustfmt::skip]
const REPORTS: &[Program] = &[
    program("ls", "1aAcdFghiGklLmnopqrRsStuvXZ", "", &["all", "almost-all", "human-readable", "color", "color="], Any),
    program("df", "ahHiklPT", "tx", &["all", "human-readable", "inodes", "total", "type=", "exclude-type="], Any),
    program("du", "0abchHklLmPsSx", "dBt", &["all", "summarize", "human-readable", "total", "apparent-size",
        "one-file-system", "max-depth=", "block-size=", "threshold=", "exclude="], Any),
    program("free", "bghklmtvw", "", &["human", "total", "wide", "mebi", "gibi"], Nothing),
    program("uptime", "ps", "", &["pretty", "since"], Nothing),
    program("hostname", "aAdfiIsy", "", &["short", "fqdn", "long", "domain", "ip-address", "all-ip-addresses"], Nothing),
    program("whoami", "", "", &[], Nothing),
    program("id", "gGnruzZ", "", &["user", "group", "groups", "name", "real"], Any),
    program("uname", "aimnoprsv", "", &["all"], Nothing),
    program("pwd", "LP", "", &[], Nothing),
    program("lsblk", "abdfJlmnOpSt", "o", &["all", "bytes", "fs", "json", "list", "output="], Any),
    program("stat", "Lft", "c", &["dereference", "file-system", "terse", "format=", "printf="], Any),
    program("ss", "046aehHilmnoOprstuwx", "f", &["all", "listening", "numeric", "processes", "tcp", "udp", "unix",
        "summary", "extended", "memory", "info", "options", "no-header", "family="], Any),
    program("netstat", "46aegilnprstuvwWx", "", &["all", "listening", "numeric", "programs", "tcp", "udp",
        "route", "interfaces", "statistics"], Nothing),
    program("lscpu", "abceJpxy", "", &["all", "json", "extended", "parse"], Nothing),
];

// Allowed only after a pipe, with no file to read or write.
#[rustfmt::skip]
const FILTERS: &[Program] = &[
    program("head", "0123456789qv", "nc", &["lines=", "bytes=", "quiet", "verbose"], Nothing),
    program("tail", "0123456789qv", "nc", &["lines=", "bytes=", "quiet", "verbose"], Nothing),
    program("wc", "clLmw", "", &["bytes", "chars", "lines", "words", "max-line-length"], Nothing),
    program("sort", "bdfghiMnrRsuVz", "kt", &["reverse", "numeric-sort", "human-numeric-sort", "version-sort",
        "unique", "ignore-case", "key=", "field-separator="], Nothing),
    program("uniq", "cdiu", "fsw", &["count", "repeated", "unique", "ignore-case"], Nothing),
];

// `docker <verb>`; global options before the verb (another host, a config folder) are refused.
#[rustfmt::skip]
const DOCKER: &[Program] = &[
    program("ps", "alqs", "fn", &["all", "latest", "quiet", "size", "no-trunc", "filter=", "format="], Nothing),
    program("images", "aq", "f", &["all", "digests", "quiet", "no-trunc", "filter=", "format="], Any),
    program("version", "", "f", &["format="], Nothing),
];

// `systemctl <verb>`. `show` is left out: it prints units' environment variables.
const SYSTEMCTL_VERBS: [&str; 6] = ["status", "is-active", "is-enabled", "is-failed", "list-units", "list-unit-files"];
const SYSTEMCTL: Program = program(
    "systemctl",
    "alq",
    "t",
    &["all", "full", "failed", "quiet", "plain", "no-pager", "no-legend", "type=", "state="],
    Any,
);

/// Whether every command in the line is a known report such as `df` or `systemctl status`, alone or piped into
/// a filter. Reading the contents of files or logs does not count. Each program's options are an allow list;
/// anything unrecognised is `false`.
pub fn is_read_only(command: &str) -> bool {
    // A shell reads braces and other control characters differently from the lexer, so neither is judged.
    let unclear = |c: char| matches!(c, '{' | '}') || (c.is_control() && !matches!(c, '\n' | '\t'));
    if command.len() > MAX_COMMAND_BYTES || command.contains(unclear) {
        return false;
    }
    let Some(segments) = lex::segments(command) else {
        return false;
    };
    !segments.is_empty() && segments.iter().all(read_only_segment)
}

fn read_only_segment(segment: &Segment) -> bool {
    let words = &segment.words;
    let plain = !segment.reads
        && segment.writes.is_empty()
        && words.len() <= MAX_SEGMENT_WORDS
        && words.iter().all(|word| !word.expands)
        && words.first().is_some_and(|first| !is_assignment(first));
    if !plain {
        return false;
    }
    let name = words[0].text.as_str();
    let arguments = &words[1..];
    let verb = arguments.first().map(|word| word.text.as_str());
    let find = |list: &'static [Program], name: &str| list.iter().find(|program| program.name == name);
    match name {
        "date" => date_shows(arguments),
        "ps" => ps_shows(arguments),
        "ip" => ip_shows(arguments),
        "grep" => segment.piped && grep_filters(arguments),
        "systemctl" => verb.is_some_and(|verb| SYSTEMCTL_VERBS.contains(&verb)) && SYSTEMCTL.accepts(&arguments[1..]),
        "docker" => verb.and_then(|verb| find(DOCKER, verb)).is_some_and(|verb| verb.accepts(&arguments[1..])),
        _ => find(REPORTS, name)
            .or_else(|| find(FILTERS, name).filter(|_| segment.piped))
            .is_some_and(|program| program.accepts(arguments)),
    }
}

impl Program {
    fn accepts(&self, arguments: &[Word]) -> bool {
        let operands = self.operands;
        self.operands_of(arguments).is_some_and(|found| matches!(operands, Any) || found.is_empty())
    }

    /// The words that are neither options nor their values, or `None` when an option is not listed.
    fn operands_of<'a>(&self, arguments: &'a [Word]) -> Option<Vec<&'a str>> {
        let mut operands = Vec::new();
        let mut words = arguments.iter().map(|word| word.text.as_str());
        while let Some(word) = words.next() {
            if let Some(long) = word.strip_prefix("--") {
                let known = match long.split_once('=') {
                    Some((name, _)) => self.long.iter().any(|option| option.strip_suffix('=') == Some(name)),
                    None => self.long.contains(&long),
                };
                if !known {
                    return None;
                }
            } else if let Some(flags) = word.strip_prefix('-').filter(|flags| !flags.is_empty()) {
                for (at, flag) in flags.char_indices() {
                    if self.valued.contains(flag) {
                        // A value that looks like an option is refused rather than guessed at.
                        if at + flag.len_utf8() == flags.len() && words.next()?.starts_with('-') {
                            return None;
                        }
                        break;
                    }
                    if !self.switches.contains(flag) {
                        return None;
                    }
                }
            } else {
                operands.push(word);
            }
        }
        Some(operands)
    }
}

// Only printing: a `+FORMAT` operand is the one kind that does not set the clock, and `-f` prints a file.
fn date_shows(arguments: &[Word]) -> bool {
    let options = program("date", "IRu", "d", &["utc", "iso-8601", "iso-8601=", "rfc-3339=", "date="], Any);
    options.operands_of(arguments).is_some_and(|operands| operands.iter().all(|operand| operand.starts_with('+')))
}

// `ps` takes options with and without a dash. The dashless `e` prints every process's environment, and a dashed
// bundle naming an unknown user is read again as dashless, so values are only taken as a separate word.
fn ps_shows(arguments: &[Word]) -> bool {
    let mut words = arguments.iter().map(|word| word.text.as_str());
    while let Some(word) = words.next() {
        let listed = match word {
            "-o" | "-eo" | "-p" | "-C" | "-u" => words.next().is_some_and(|value| !value.starts_with('-')),
            "-aux" | "--forest" | "--no-headers" => true,
            _ if word.starts_with("--") => word.starts_with("--sort=") || word.starts_with("--ppid="),
            _ => match word.strip_prefix('-') {
                Some(flags) => !flags.is_empty() && flags.chars().all(|flag| "AaefFHjlLTwxy".contains(flag)),
                None => word.chars().all(|flag| "afluwx".contains(flag)) || word.chars().all(|c| c.is_ascii_digit()),
            },
        };
        if !listed {
            return false;
        }
    }
    true
}

// `ip` accepts abbreviated verbs, so only the listing verbs are accepted, spelled out. Its options are matched
// whole: `-b` runs a batch file and `-n` enters another namespace.
fn ip_shows(arguments: &[Word]) -> bool {
    const OPTIONS: [&str; 18] = [
        "-4", "-6", "-br", "-brief", "-s", "-stats", "-d", "-details", "-o", "-oneline", "-j", "-json", "-p",
        "-pretty", "-c", "-color", "-h", "-human",
    ];
    let mut words = arguments.iter().map(|word| word.text.as_str()).skip_while(|word| OPTIONS.contains(word));
    let route = match words.next() {
        Some("addr" | "address" | "a" | "link" | "l") => false,
        Some("route" | "r") => true,
        _ => return false,
    };
    // Whatever follows a listing verb only narrows the listing.
    match words.next() {
        None | Some("show" | "list") => true,
        Some("get") => route,
        _ => false,
    }
}

// One pattern, given as an operand or with `-e`, and no file: `-f`, `-r` and `-R` are not listed.
fn grep_filters(arguments: &[Word]) -> bool {
    let options = program(
        "grep",
        "0123456789cEFhHilLnoPqsvwxz",
        "eABCm",
        &[
            "ignore-case",
            "invert-match",
            "count",
            "line-number",
            "only-matching",
            "word-regexp",
            "quiet",
            "extended-regexp",
            "fixed-strings",
            "perl-regexp",
            "line-buffered",
            "color",
            "color=",
            "regexp=",
            "after-context=",
            "before-context=",
            "context=",
            "max-count=",
        ],
        Any,
    );
    let pattern_in_option = arguments.iter().any(|word| {
        word.text.starts_with("--regexp=")
            || word.text.strip_prefix('-').is_some_and(|flags| {
                !flags.starts_with('-') && flags.chars().find(|flag| "eABCm".contains(*flag)) == Some('e')
            })
    });
    options.operands_of(arguments).is_some_and(|operands| operands.len() == usize::from(!pattern_in_option))
}
