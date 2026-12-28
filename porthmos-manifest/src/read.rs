//! File access inside the repository: no path leaves it, no symlink is followed, no file is unbounded.

use std::{
    fs,
    io::{ErrorKind, Read},
    path::Path,
};

use porthmos_error::Error;
use porthmos_redact::redact_text;

use crate::{MAX_FILE_BYTES, model::is_name};

const MAX_DIRECTORY_ENTRIES: usize = 256;

// The one place errors are made: keys come from the file, so both texts are redacted.
pub(crate) fn error(code: &'static str, affects: impl AsRef<str>, cause: impl AsRef<str>) -> Error {
    Error::new(code).affects(redact_text(affects.as_ref()).text).cause(redact_text(cause.as_ref()).text)
}

pub(crate) fn editable(root: &Path, file: &str) -> Result<(), Error> {
    let env = file.strip_prefix("env/").and_then(|name| name.strip_suffix(".toml"));
    if file != "project.toml" && !env.is_some_and(is_name) {
        return Err(error("manifest.path", file, "not project.toml or env/<name>.toml"));
    }
    match exists(root, file) {
        Ok(_) => Ok(()),
        Err(problem) => Err(problem),
    }
}

/// Whether `file` (relative, `/` separated, already checked for `..`) is there as a regular file reached
/// through real directories.
// shortcut: checked before opening, so a checkout changed during the read is not covered; open with
// O_NOFOLLOW per component if something else can write to the checkout.
pub(crate) fn exists(root: &Path, file: &str) -> Result<bool, Error> {
    let mut path = root.to_path_buf();
    let mut parts = file.split('/').peekable();
    while let Some(part) = parts.next() {
        path.push(part);
        let kind = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata.file_type(),
            Err(problem) if problem.kind() == ErrorKind::NotFound => return Ok(false),
            Err(problem) => return Err(error("manifest.read", file, problem.kind().to_string())),
        };
        if kind.is_symlink() {
            return Err(error("manifest.path", file, "symbolic links are not allowed"));
        }
        let expected = if parts.peek().is_some() { kind.is_dir() } else { kind.is_file() };
        if !expected {
            return Err(error("manifest.path", file, "not a regular file in a directory"));
        }
    }
    Ok(true)
}

pub(crate) fn file(root: &Path, file: &str) -> Result<String, Error> {
    if !exists(root, file)? {
        return Err(error("manifest.read", file, "file not found"));
    }
    let mut bytes = Vec::new();
    fs::File::open(root.join(file))
        .and_then(|handle| handle.take(MAX_FILE_BYTES as u64 + 1).read_to_end(&mut bytes))
        .map_err(|problem| error("manifest.read", file, problem.kind().to_string()))?;
    if bytes.len() > MAX_FILE_BYTES {
        return Err(error("manifest.too_large", file, "larger than 1 MiB"));
    }
    String::from_utf8(bytes).map_err(|_| error("manifest.read", file, "not UTF-8"))
}

/// The names of the `.toml` files directly in `directory`, without the suffix. A missing directory is empty.
pub(crate) fn toml_names(root: &Path, directory: &str) -> Result<Vec<String>, Error> {
    let fail = |cause: &str| error("manifest.read", directory, cause);
    let path = root.join(directory);
    match fs::symlink_metadata(&path) {
        Err(problem) if problem.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Ok(metadata) if metadata.is_dir() => {}
        _ => return Err(error("manifest.path", directory, "not a directory")),
    }
    let mut names = Vec::new();
    for (count, entry) in fs::read_dir(path).map_err(|_| fail("cannot list"))?.enumerate() {
        if count == MAX_DIRECTORY_ENTRIES {
            return Err(error("manifest.too_large", directory, "more than 256 entries"));
        }
        let name = entry.map_err(|_| fail("cannot list"))?.file_name();
        let name = name.to_str().ok_or_else(|| fail("a file name is not UTF-8"))?;
        if let Some(name) = name.strip_suffix(".toml") {
            names.push(name.to_string());
        }
    }
    names.sort();
    Ok(names)
}
