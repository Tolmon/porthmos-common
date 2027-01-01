//! Loading and validation.

use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroU16,
    path::Path,
};

use porthmos_error::Error;
use serde::de::DeserializeOwned;
use toml_edit::Document;

use crate::{
    FORMAT, MAX_FILE_BYTES,
    model::{Apply, Build, EnvFile, EnvValue, Environment, Manifest, Project, SecretRef, is_name, is_production},
    read,
    secrets::{self, Lines},
};

const MAX_ERRORS: usize = 100;

#[derive(Default)]
struct Errors(Vec<Error>);

impl Errors {
    fn add(&mut self, code: &'static str, affects: impl AsRef<str>, cause: impl AsRef<str>) {
        if self.0.len() < MAX_ERRORS {
            self.0.push(read::error(code, affects, cause));
        }
    }
}

/// A parsed file, kept to tell the line of a problem.
struct Source<'a> {
    file: &'a str,
    text: &'a str,
    lines: Lines,
    document: Document<&'a str>,
}

impl Source<'_> {
    /// `file:line key.path`, with the line of the deepest key that is written in the file.
    fn at(&self, path: &[&str]) -> String {
        let mut item = self.document.as_item();
        let mut offset = None;
        for part in path {
            let Some((key, next)) = item.as_table_like().and_then(|table| table.get_key_value(part)) else { break };
            offset = key.span().or_else(|| next.span()).map(|span| span.start).or(offset);
            item = next;
        }
        let line = offset.map_or(String::new(), |offset| format!(":{}", self.lines.at(offset)));
        format!("{}{line} {}", self.file, path.join("."))
    }
}

fn parse<'a>(file: &'a str, text: &'a str, errors: &mut Errors) -> Option<Source<'a>> {
    // The parser's messages quote the file, so only the line is kept.
    match Document::parse(text) {
        Ok(document) => {
            for line in secrets::scan(text, &document) {
                errors.add("manifest.plaintext_secret", format!("{file}:{line}"), "looks like a credential");
            }
            Some(Source { file, text, lines: Lines::new(text), document })
        }
        Err(problem) => {
            let line = Lines::new(text).at(problem.span().map_or(0, |span| span.start));
            errors.add("manifest.syntax", format!("{file}:{line}"), "not valid TOML");
            None
        }
    }
}

fn schema<T: DeserializeOwned>(source: &Source, errors: &mut Errors) -> Option<T> {
    toml_edit::de::from_str(source.text)
        .map_err(|problem| {
            let line = source.lines.at(problem.span().map_or(0, |span| span.start));
            // Other messages repeat the value or key they reject.
            let cause = match problem.message() {
                message if message.starts_with("missing field") => message,
                message if message.starts_with("unknown field") => "unknown key",
                _ => "wrong type or value",
            };
            errors.add("manifest.invalid", format!("{}:{line}", source.file), cause);
        })
        .ok()
}

/// `replaced` stands in for one file's contents, to validate it before it is written.
pub(crate) fn load(root: &Path, replaced: Option<(&str, &str)>) -> Result<Manifest, Vec<Error>> {
    let mut errors = Errors::default();
    let manifest = build(root, replaced, &mut errors);
    match manifest {
        Some(manifest) if errors.0.is_empty() => Ok(manifest),
        _ => Err(errors.0),
    }
}

fn contents(root: &Path, file: &str, replaced: Option<(&str, &str)>, errors: &mut Errors) -> Option<String> {
    let text = match replaced {
        Some((name, text)) if name == file && text.len() > MAX_FILE_BYTES => {
            Err(read::error("manifest.too_large", file, "larger than 1 MiB"))
        }
        Some((name, text)) if name == file => Ok(text.to_string()),
        _ => read::file(root, file),
    };
    text.map_err(|error| errors.0.push(error)).ok()
}

fn build(root: &Path, replaced: Option<(&str, &str)>, errors: &mut Errors) -> Option<Manifest> {
    let text = contents(root, "project.toml", replaced, errors)?;
    let source = parse("project.toml", &text, errors)?;
    // Checked first: a newer format would otherwise show up as unknown keys.
    if source.document.get("format").and_then(|item| item.as_integer()).is_some_and(|format| format > FORMAT) {
        errors.add("manifest.format_newer", source.at(&["format"]), "newer than this version reads; update Porthmos");
        return None;
    }
    let project: Project = schema(&source, errors)?;
    if source.document.get("format").and_then(|item| item.as_integer()) != Some(FORMAT) {
        errors.add("manifest.invalid", source.at(&["format"]), "format must be 1");
    }
    if !is_name(&project.name) {
        errors.add("manifest.name", source.at(&["name"]), "not a name: a-z, 0-9 and -, at most 63");
    }
    // The Node's own secrets are `secret://node/...`, which a project of that name could name.
    if project.name == "node" {
        errors.add("manifest.name", source.at(&["name"]), "`node` is reserved for the Node's own secrets");
    }
    let mut hosts = BTreeSet::new();
    for host in &project.hosts {
        if !is_name(host) || !hosts.insert(host.as_str()) {
            errors.add("manifest.name", source.at(&["hosts"]), "a host name is invalid or repeated");
        }
    }

    let mut files = read::toml_names(root, "env").map_err(|error| errors.0.push(error)).ok()?;
    if let Some(name) = replaced.and_then(|(file, _)| file.strip_prefix("env/")?.strip_suffix(".toml"))
        && !files.iter().any(|file| file == name)
    {
        files.push(name.to_string());
    }
    for name in &files {
        if !project.environments.contains_key(name) {
            errors.add("manifest.undeclared_environment", format!("env/{name}.toml"), "not declared in project.toml");
        }
    }

    for name in read::toml_names(root, "blueprints").map_err(|error| errors.0.push(error)).ok()? {
        check_blueprint(root, &format!("blueprints/{name}.toml"), errors);
    }

    let mut environments = BTreeMap::new();
    let mut route_hosts = BTreeSet::new();
    for (name, policy) in project.environments {
        if !is_name(&name) {
            errors.add("manifest.name", source.at(&["environments", &name]), "not a name");
            continue;
        }
        if policy.apply == Apply::Auto && is_production(&name) {
            let at = source.at(&["environments", &name, "apply"]);
            errors.add("manifest.auto_production", at, "production may not apply automatically; use ask");
        }
        let file = format!("env/{name}.toml");
        let mut env = EnvFile::default();
        if files.contains(&name)
            && let Some(text) = contents(root, &file, replaced, errors)
            && let Some(source) = parse(&file, &text, errors)
            && let Some(parsed) = schema::<EnvFile>(&source, errors)
        {
            check_environment(root, &source, (&project.name, &name), &hosts, &parsed, errors);
            for host in parsed.routes.keys() {
                if !route_hosts.insert(host.clone()) {
                    let at = source.at(&["routes", host]);
                    errors.add("manifest.route_conflict", at, "another environment routes this host");
                }
            }
            env = parsed;
        }
        let EnvFile { blueprints, apps, routes } = env;
        let environment = Environment { apply: policy.apply, drift: policy.drift, blueprints, apps, routes };
        environments.insert(name, environment);
    }
    Some(Manifest { name: project.name, hosts: project.hosts, environments })
}

// Their format is not defined here, so only secrets are looked for.
fn check_blueprint(root: &Path, file: &str, errors: &mut Errors) {
    let Some(text) = contents(root, file, None, errors) else { return };
    let Some(source) = parse(file, &text, errors) else { return };
    secrets::strings(source.document.as_item(), "", &mut |key, value, start| {
        if secrets::secret_name(key) && SecretRef::parse(value).is_none() {
            let at = format!("{file}:{}", source.lines.at(start));
            errors.add("manifest.plaintext_secret", at, "this key needs a secret reference");
        }
    });
}

fn is_env_name(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && text.bytes().next().is_some_and(|b| !b.is_ascii_digit())
}

fn is_route_host(text: &str) -> bool {
    text.len() <= 253 && text.split('.').all(is_name)
}

fn is_image(text: &str) -> bool {
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b"._/:@-".contains(&b);
    // `@` only introduces a digest, never a user.
    !text.is_empty() && text.bytes().all(allowed) && text.split('@').skip(1).all(|part| part.starts_with("sha256:"))
}

/// The registry name a server gives what it built; no manifest may name one, so no app can run another's build.
const BUILT: &str = "porthmos.invalid";

/// The field of `build` that cannot be taken, and why. Nothing it lets through means anything else to Git, BuildKit
/// or a shell; where the host resolves to is the builder's to limit.
fn wrong_build(build: &Build) -> Option<(&'static str, &'static str)> {
    let plain =
        |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b));
    let url = build.git.strip_prefix("https://").and_then(|rest| rest.split_once('/'));
    let url_ok = url.is_some_and(|(host, path)| {
        host.contains('.') && plain(host) && plain(path) && path.ends_with(".git") && !path.contains("..")
    });
    if build.git.len() > 400 || !url_ok {
        return Some(("git", "a public repository, as https://host/path.git"));
    }
    let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    if !matches!(build.commit.len(), 40 | 64) || !build.commit.bytes().all(hex) {
        return Some(("commit", "the full commit hash, not a branch or a tag"));
    }
    let folder_ok = |folder: &str| {
        folder.len() <= 100 && plain(folder) && !folder.starts_with(['-', '/']) && !folder.contains("..")
    };
    (!build.folder.as_deref().is_none_or(folder_ok)).then_some(("folder", "a folder inside the repository"))
}

fn check_environment(
    root: &Path, source: &Source, (project, environment): (&str, &str), hosts: &BTreeSet<&str>, env: &EnvFile,
    errors: &mut Errors,
) {
    let check_hosts = |path: [&str; 2], listed: &[String], errors: &mut Errors| {
        if !is_name(path[1]) {
            errors.add("manifest.name", source.at(&path), "not a name");
        }
        if listed.iter().any(|host| !hosts.contains(host.as_str())) {
            let at = source.at(&[path[0], path[1], "hosts"]);
            errors.add("manifest.unknown_reference", at, "a host is not listed in project.toml");
        }
    };
    let check_reference = |path: &[&str], value: &str, errors: &mut Errors| {
        let own = SecretRef::parse(value).is_some_and(|r| r.project == project && r.environment == environment);
        if !own {
            let cause = "must be secret://<this project>/<this environment>/<name>, as the whole value";
            errors.add("manifest.secret_ref", source.at(path), cause);
        }
    };

    for (name, blueprint) in &env.blueprints {
        check_hosts(["blueprints", name], &blueprint.hosts, errors);
        let at = || source.at(&["blueprints", name, "source"]);
        let builtin = blueprint.source.strip_prefix("builtin:").is_some_and(is_name);
        let own = blueprint.source.strip_prefix("blueprints/").and_then(|file| file.strip_suffix(".toml"));
        if own.is_some_and(is_name) {
            match read::exists(root, &blueprint.source) {
                Ok(true) => {}
                Ok(false) => errors.add("manifest.unknown_reference", at(), "no such blueprint file"),
                Err(error) => errors.0.push(error),
            }
        } else if !builtin {
            errors.add("manifest.path", at(), "must be builtin:<name> or blueprints/<name>.toml");
        }
    }

    let mut ports: BTreeMap<(&str, NonZeroU16), &str> = BTreeMap::new();
    for (name, app) in &env.apps {
        check_hosts(["apps", name], &app.hosts, errors);
        match &app.build {
            None => {
                let at = || source.at(&["apps", name, "image"]);
                if app.image.contains("secret://") {
                    errors.add("manifest.secret_ref", at(), "references are allowed in env and files only");
                } else if !is_image(&app.image) || app.image.split('/').next() == Some(BUILT) {
                    errors.add("manifest.value", at(), "not an image reference, and no build is given");
                }
            }
            Some(build) if app.image.is_empty() => {
                if let Some((field, cause)) = wrong_build(build) {
                    errors.add("manifest.value", source.at(&["apps", name, "build", field]), cause);
                }
            }
            Some(_) => errors.add("manifest.invalid", source.at(&["apps", name]), "exactly one of image and build"),
        }
        for host in app.hosts.iter().collect::<BTreeSet<_>>() {
            for port in app.ports.iter().map(|port| port.host) {
                if ports.insert((host, port), name).is_some() {
                    let at = source.at(&["apps", name, "ports"]);
                    errors.add("manifest.port_conflict", at, format!("port {port} is taken on a host"));
                }
            }
        }
        for (key, value) in &app.env {
            let path = ["apps", name, "env", key];
            if !is_env_name(key) {
                errors.add("manifest.name", source.at(&path), "not a variable name");
            }
            match value {
                EnvValue::Text(text) if text.contains("secret://") => check_reference(&path, text, errors),
                EnvValue::Text(_) if secrets::secret_name(key) => {
                    let cause = "this name needs a secret reference, or { plain = \"...\" } if it is not a secret";
                    errors.add("manifest.plaintext_secret", source.at(&path), cause);
                }
                _ => {}
            }
        }
        for (key, value) in &app.files {
            let path = ["apps", name, "files", key];
            if !is_name(key) {
                errors.add("manifest.name", source.at(&path), "not a file name");
            }
            if value.starts_with("secret://") {
                check_reference(&path, value, errors);
            } else {
                errors.add("manifest.plaintext_secret", source.at(&path), "a file is always a secret reference");
            }
        }
    }

    for (host, route) in &env.routes {
        if !is_route_host(host) {
            errors.add("manifest.name", source.at(&["routes", host]), "not a lower-case host name");
        }
        if !env.apps.contains_key(&route.app) {
            let at = source.at(&["routes", host, "app"]);
            errors.add("manifest.unknown_reference", at, "no such app in this environment");
        }
    }
}
