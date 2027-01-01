//! The manifest repository: files in git that say what should exist. Secrets are references, never values.
//!
//! [`load`] reads and validates a checked-out repository, which is treated as untrusted input. [`open`] and
//! [`save`] edit one file, keeping comments and order. The format is described in the crate's README.
//!
//! Errors are [`porthmos_error::Error`] values: `affects` is `file:line key`, `cause` says why in plain
//! English, and neither ever holds a value from the repository that looks like a secret.
#![warn(missing_docs)]

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;

mod check;
mod model;
mod read;
mod resources;
mod secrets;

use std::{io::Write, path::Path};

pub use model::{
    App, Apply, Blueprint, Build, Drift, EnvValue, Environment, Manifest, Plain, Port, Route, SecretRef, Tls,
};
use porthmos_error::Error;
pub use resources::{Certainty, Inventory, Kind, ManifestId, Owner, Relation, ResourceRef};
pub use secrets::scan as credential_lines;
pub use toml_edit;
use toml_edit::DocumentMut;

/// The newest manifest format this version reads and writes.
pub const FORMAT: i64 = 1;

/// The largest file read from a manifest repository.
pub const MAX_FILE_BYTES: usize = 1024 * 1024;

/// Reads and validates the repository checked out at `root`. Returns every problem found, up to 100; a file that
/// is not valid TOML or does not fit the schema reports its first problem only.
pub fn load(root: &Path) -> Result<Manifest, Vec<Error>> {
    check::load(root, None)
}

/// Reads one manifest file (`project.toml` or `env/<name>.toml`) for editing.
pub fn open(root: &Path, file: &str) -> Result<DocumentMut, Vec<Error>> {
    let text = read::editable(root, file).and_then(|()| read::file(root, file)).map_err(|error| vec![error])?;
    // The parser's own message quotes the file, so it is dropped.
    text.parse().map_err(|_| vec![read::error("manifest.syntax", file, "not valid TOML")])
}

/// Writes `document` to `file` if the repository is still valid with it, and returns the new manifest. On any
/// error, such as a plaintext secret, nothing is written. Line endings are written as `\n`.
pub fn save(root: &Path, file: &str, document: &DocumentMut) -> Result<Manifest, Vec<Error>> {
    read::editable(root, file).map_err(|error| vec![error])?;
    let text = document.to_string();
    let manifest = check::load(root, Some((file, &text)))?;
    let target = root.join(file);
    let write = || -> std::io::Result<()> {
        let directory = target.parent().unwrap_or(root);
        let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
        temporary.write_all(text.as_bytes())?;
        if let Ok(metadata) = target.metadata() {
            temporary.as_file().set_permissions(metadata.permissions())?;
        }
        temporary.as_file().sync_all()?;
        temporary.persist(&target)?;
        Ok(())
    };
    write().map_err(|error| vec![read::error("manifest.write", file, error.kind().to_string())])?;
    Ok(manifest)
}
