use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde_json::json;

use crate::record::{Actor, Entry, EntryError, GENESIS, Outcome, Record, seal};
use crate::verify::{ROTATE, Verdict, read_record, scan, verify};

const BLOCK_BYTES: u64 = 4096;
pub(crate) const MAX_LINE_BYTES: usize = 64 * 1024;
const CHAIN_BREAK: &str = "chain_break";
/// When to start a new file, and how many old ones to keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Rotation {
    /// The file is rotated before an append once it has reached this size.
    pub max_bytes: u64,
    /// How many rotated files (`log.1`, `log.2`, ...) to keep. At least one is always kept.
    pub kept_files: usize,
}

impl Rotation {
    /// Rotate at `max_bytes` and keep `kept_files` old files.
    pub fn new(max_bytes: u64, kept_files: usize) -> Rotation {
        Rotation { max_bytes, kept_files }
    }
}

impl Default for Rotation {
    /// 10 MiB and 5 old files.
    fn default() -> Rotation {
        Rotation::new(10 * 1024 * 1024, 5)
    }
}

/// Why an append failed.
#[derive(Debug)]
#[non_exhaustive]
pub enum AuditError {
    /// The entry was refused.
    Entry(EntryError),
    /// The file could not be read, written or locked.
    Io(std::io::Error),
}

impl std::fmt::Display for AuditError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AuditError::Entry(error) => error.fmt(formatter),
            AuditError::Io(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for AuditError {}

impl From<EntryError> for AuditError {
    fn from(error: EntryError) -> AuditError {
        AuditError::Entry(error)
    }
}

impl From<std::io::Error> for AuditError {
    fn from(error: std::io::Error) -> AuditError {
        AuditError::Io(error)
    }
}

struct Inner {
    path: PathBuf,
    clock: fn() -> DateTime<Utc>,
    rotation: Rotation,
}

pub(crate) fn numbered(path: &Path, number: usize) -> PathBuf {
    suffixed(path, &number.to_string())
}

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".");
    name.push(suffix);
    PathBuf::from(name)
}

fn open_private(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

pub(crate) fn lock_path(path: &Path) -> PathBuf {
    suffixed(path, "lock")
}

/// An append-only log in one JSON-lines file. Cloning is cheap; clones and other processes appending to the
/// same file take turns through a lock file.
///
/// Every method that touches the file **blocks** (file lock, `fsync`). From async code, call it inside
/// `spawn_blocking` or your runtime's equivalent.
#[derive(Clone)]
pub struct AuditLog {
    inner: Arc<Inner>,
}

enum Tail {
    Empty,
    Record { record: Box<Record>, terminated: bool },
    Damaged,
}

struct Next {
    text: String,
    seq: u64,
    prev: String,
}

fn marker_entry(action: &str, outcome: Outcome, summary: String) -> Entry {
    Entry::new(Actor::System, action, outcome).with_payload(json!({ "summary": summary }))
}

fn read_tail(file: &mut File) -> std::io::Result<Tail> {
    let length = file.metadata()?.len();
    if length == 0 {
        return Ok(Tail::Empty);
    }
    let mut start = length;
    let mut buffer: Vec<u8> = Vec::new();
    let terminated = loop {
        let block = BLOCK_BYTES.min(start);
        start -= block;
        let mut chunk = vec![0u8; block as usize];
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut chunk)?;
        chunk.extend_from_slice(&buffer);
        buffer = chunk;
        let trailing = buffer.last() == Some(&b'\n');
        let body = if trailing { &buffer[..buffer.len() - 1] } else { &buffer[..] };
        if body.contains(&b'\n') || start == 0 {
            break trailing;
        }
        if buffer.len() > MAX_LINE_BYTES + 1 {
            return Ok(Tail::Damaged);
        }
    };
    let body = if terminated { &buffer[..buffer.len() - 1] } else { &buffer[..] };
    let line = body.rsplit(|byte| *byte == b'\n').next().unwrap_or(&[]);
    if line.len() > MAX_LINE_BYTES {
        return Ok(Tail::Damaged);
    }
    Ok(match read_record(line) {
        Ok(record) => Tail::Record { record: Box::new(record), terminated },
        Err(_) => Tail::Damaged,
    })
}

impl AuditLog {
    /// Opens the log with the default [`Rotation`]. Nothing is created until the first append. A damaged
    /// log gets a chain-break marker, so the damage stays on record and appending can go on. Blocks.
    pub fn open(path: &Path, clock: fn() -> DateTime<Utc>) -> std::io::Result<AuditLog> {
        Self::open_with(path, clock, Rotation::default())
    }

    /// Like [`open`](Self::open), with your own rotation settings.
    pub fn open_with(path: &Path, clock: fn() -> DateTime<Utc>, rotation: Rotation) -> std::io::Result<AuditLog> {
        let log = AuditLog { inner: Arc::new(Inner { path: path.to_path_buf(), clock, rotation }) };
        if let Verdict::Broken { .. } = verify(path)? {
            log.locked(|file| {
                let next = log.break_chain(file)?;
                if let Some(next) = next {
                    file.write_all(next.text.as_bytes())?;
                    file.sync_data()?;
                }
                Ok(())
            })
            .map_err(|error| match error {
                AuditError::Io(error) => error,
                AuditError::Entry(error) => std::io::Error::other(error),
            })?;
        }
        Ok(log)
    }

    /// The current file.
    pub fn path(&self) -> &Path {
        &self.inner.path
    }

    /// Writes `entry` and syncs it to disk before returning. Blocks.
    pub fn append(&self, entry: Entry) -> Result<Record, AuditError> {
        seal(entry.clone(), 0, (self.inner.clock)(), GENESIS)?;
        self.locked(|file| {
            if file.metadata()?.len() >= self.inner.rotation.max_bytes {
                self.rotate(file)?;
            }
            let mut next = match read_tail(file)? {
                Tail::Empty => Next { text: String::new(), seq: 0, prev: GENESIS.to_string() },
                Tail::Record { record, terminated } => Next {
                    text: if terminated { String::new() } else { "\n".to_string() },
                    seq: record.seq + 1,
                    prev: record.hash,
                },
                Tail::Damaged => {
                    self.break_chain(file)?.unwrap_or(Next { text: String::new(), seq: 0, prev: GENESIS.to_string() })
                }
            };
            let record = seal(entry, next.seq, (self.inner.clock)(), &next.prev)?;
            next.text.push_str(&record.to_line());
            next.text.push('\n');
            file.write_all(next.text.as_bytes())?;
            file.sync_data()?;
            Ok(record)
        })
    }

    fn rotate(&self, file: &mut File) -> Result<(), AuditError> {
        if matches!(read_tail(file)?, Tail::Damaged)
            && let Some(next) = self.break_chain(file)?
        {
            file.write_all(next.text.as_bytes())?;
        }
        let Tail::Record { record, .. } = read_tail(file)? else {
            return Ok(());
        };
        let marker = marker_entry(ROTATE, Outcome::Ok, "continues from the previous log file".to_string());
        let marker = seal(marker, record.seq + 1, (self.inner.clock)(), &record.hash)?;
        let path = &self.inner.path;
        let kept = self.inner.rotation.kept_files.max(1);
        // Files left over from a larger setting would no longer follow the ones that are kept.
        let mut extra = kept + 1;
        while numbered(path, extra).exists() {
            fs::remove_file(numbered(path, extra))?;
            extra += 1;
        }
        for number in (1..kept).rev() {
            let from = numbered(path, number);
            if from.exists() {
                fs::rename(from, numbered(path, number + 1))?;
            }
        }
        fs::rename(path, numbered(path, 1))?;
        *file = open_private(path)?;
        file.write_all(format!("{}\n", marker.to_line()).as_bytes())?;
        file.sync_data()?;
        Ok(())
    }

    fn break_chain(&self, file: &mut File) -> Result<Option<Next>, AuditError> {
        let mut bytes = Vec::new();
        file.seek(SeekFrom::Start(0))?;
        file.read_to_end(&mut bytes)?;
        let scanned = scan(&bytes);
        let Verdict::Broken { at_line, .. } = scanned.verdict else {
            return Ok(None);
        };
        let (seq, prev) = scanned.last_valid.map(|(seq, hash)| (seq + 1, hash)).unwrap_or((0, GENESIS.to_string()));
        let marker = marker_entry(CHAIN_BREAK, Outcome::Failed, format!("first broken line: {at_line}"));
        let marker = seal(marker, seq, (self.inner.clock)(), &prev)?;
        let mut text = String::new();
        if !bytes.is_empty() && bytes.last() != Some(&b'\n') {
            text.push('\n');
        }
        text.push_str(&marker.to_line());
        text.push('\n');
        Ok(Some(Next { text, seq: marker.seq + 1, prev: marker.hash }))
    }

    fn locked<T>(&self, work: impl FnOnce(&mut File) -> Result<T, AuditError>) -> Result<T, AuditError> {
        if let Some(parent) = self.inner.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let guard = open_private(&lock_path(&self.inner.path))?;
        guard.lock()?;
        let result = open_private(&self.inner.path).map_err(AuditError::from).and_then(|mut file| work(&mut file));
        let _ = guard.unlock();
        result
    }
}

#[cfg(test)]
mod tests;
