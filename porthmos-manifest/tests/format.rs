//! The format against the fixtures.

mod common;

use std::{fs, path::Path};

use common::{codes, repo};
use porthmos_manifest::{Apply, Drift, EnvValue, MAX_FILE_BYTES, SecretRef, load, open, save, toml_edit};

fn fixture(path: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(path)
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn the_example_repository_loads() {
    let manifest = load(&fixture("valid/shop")).unwrap();
    assert_eq!((manifest.name.as_str(), manifest.hosts.as_slice()), ("shop", &["web1".to_string()][..]));
    let [dev, staging, prod] = ["dev", "staging", "prod"].map(|name| &manifest.environments[name]);
    assert_eq!((dev.apply, dev.drift), (Apply::Auto, Drift::Correct));
    assert_eq!((staging.apply, staging.drift), (Apply::Ask, Drift::Report));
    assert_eq!(prod.blueprints.len(), 2);
    let env = &prod.apps["web"].env;
    let EnvValue::Text(url) = &env["DATABASE_URL"] else { panic!() };
    assert_eq!(SecretRef::parse(url).unwrap().name, "database-url");
    assert!(matches!(env["PUBLIC_KEY"], EnvValue::Plain(_)));
}

#[test]
fn each_invalid_repository_is_refused_for_its_reason() {
    for (case, code, at) in [
        ("plaintext-password", "manifest.plaintext_secret", "env/dev.toml:5 apps.web.env.DB_PASSWORD"),
        ("credential-in-harmless-key", "manifest.plaintext_secret", "env/dev.toml:5"),
        ("cross-env-reference", "manifest.secret_ref", "env/dev.toml:5 apps.web.env.DB_PASSWORD"),
        ("unknown-key", "manifest.invalid", "project.toml:6"),
        ("newer-format", "manifest.format_newer", "project.toml:1 format"),
        ("dangling-host", "manifest.unknown_reference", "env/dev.toml:3 apps.web.hosts"),
        ("duplicate-port", "manifest.port_conflict", "env/dev.toml:4 apps.web.ports"),
        ("path-escape", "manifest.path", "env/dev.toml:3 blueprints.x.source"),
    ] {
        let errors = load(&fixture("invalid").join(case)).unwrap_err();
        assert_eq!((codes(&errors), errors[0].affects.as_str()), (vec![code], at), "{case}");
    }
}

#[test]
fn saving_an_unchanged_file_is_byte_identical_and_a_change_touches_one_line() {
    let dir = tempfile::tempdir().unwrap();
    copy(&fixture("valid/shop"), dir.path());
    for file in ["project.toml", "env/dev.toml", "env/staging.toml", "env/prod.toml"] {
        let before = fs::read_to_string(dir.path().join(file)).unwrap();
        save(dir.path(), file, &open(dir.path(), file).unwrap()).unwrap();
        assert_eq!(fs::read_to_string(dir.path().join(file)).unwrap(), before, "{file}");
    }

    let file = "env/prod.toml";
    let before = fs::read_to_string(dir.path().join(file)).unwrap();
    let mut document = open(dir.path(), file).unwrap();
    let image = document["apps"]["web"]["image"].as_value_mut().unwrap();
    let mut new = toml_edit::Value::from("ghcr.io/acme/shop:1.5.0");
    *new.decor_mut() = image.decor().clone();
    *image = new;
    save(dir.path(), file, &document).unwrap();
    let after = fs::read_to_string(dir.path().join(file)).unwrap();
    assert_eq!(after, before.replace("shop:1.4.2", "shop:1.5.0"));
}

#[test]
fn production_may_not_apply_automatically() {
    let dir = repo("");
    let mut project = open(dir.path(), "project.toml").unwrap();
    project["environments"]["prod"]["apply"] = toml_edit::value("auto");
    let errors = save(dir.path(), "project.toml", &project).unwrap_err();
    assert_eq!(codes(&errors), ["manifest.auto_production"]);
}

#[test]
fn every_problem_is_reported_at_once() {
    let app = "[apps.web]\nimage = \"\"\nhosts = [\"nope\"]\n[routes.\"a.example.com\"]\napp = \"gone\"\nport = 1\n";
    let errors = load(repo(app).path()).unwrap_err();
    assert_eq!(codes(&errors), ["manifest.unknown_reference", "manifest.value", "manifest.unknown_reference"]);
}

#[test]
fn untrusted_input_is_bounded() {
    let big = "#".repeat(MAX_FILE_BYTES + 1);
    assert_eq!(codes(&load(repo(&big).path()).unwrap_err()), ["manifest.too_large"]);
    let deep = format!("a = {}{}", "[".repeat(100_000), "]".repeat(100_000));
    assert_eq!(codes(&load(repo(&deep).path()).unwrap_err()), ["manifest.syntax"]);
    let dotted = vec!["a"; 100_000].join(".");
    for nested in [format!("{dotted} = 1"), format!("[{dotted}]")] {
        assert!(load(repo(&nested).path()).is_err());
    }
    let comments = "# password = x-1\n".repeat(50_000);
    assert_eq!(load(repo(&comments).path()).unwrap_err().len(), 100);
    let many = (0..2000).map(|n| format!("[apps.a{n}]\nimage=\"\"\nhosts=[]\n")).collect::<String>();
    assert_eq!(load(repo(&many).path()).unwrap_err().len(), 100);
}

#[test]
fn only_manifest_files_can_be_edited() {
    let dir = repo("");
    let document = open(dir.path(), "env/dev.toml").unwrap();
    for file in ["../project.toml", "env/../../x.toml", "/etc/passwd", "blueprints/a.toml", "README.md"] {
        assert_eq!(codes(&open(dir.path(), file).unwrap_err()), ["manifest.path"], "{file}");
        assert_eq!(codes(&save(dir.path(), file, &document).unwrap_err()), ["manifest.path"], "{file}");
    }
}

#[cfg(unix)]
#[test]
fn symbolic_links_are_not_followed() {
    use std::os::unix::fs::symlink;
    let outside = repo("");
    for (link, target) in [("env/dev.toml", "env/dev.toml"), ("env", "env"), ("project.toml", "project.toml")] {
        let dir = repo("");
        let link = dir.path().join(link);
        if link.is_dir() {
            fs::remove_dir_all(&link).unwrap()
        } else {
            fs::remove_file(&link).unwrap()
        }
        symlink(outside.path().join(target), &link).unwrap();
        let errors = load(dir.path()).unwrap_err();
        assert_eq!(codes(&errors), ["manifest.path"], "{link:?}");
    }
}

#[test]
fn a_project_cannot_be_named_node() {
    let dir = repo("");
    let file = dir.path().join("project.toml");
    let project = fs::read_to_string(&file).unwrap();
    fs::write(&file, project.replace("\"shop\"", "\"node\"")).unwrap();
    assert_eq!(codes(&load(dir.path()).unwrap_err()), ["manifest.name"]);
}

#[test]
fn a_port_is_a_number_or_a_host_and_an_app_port() {
    let project = "format = 1\nname = \"shop\"\nhosts = [\"web1\"]\n[environments.dev]\n";
    let read = |ports: &str| {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("env")).unwrap();
        std::fs::write(dir.path().join("project.toml"), project).unwrap();
        let app = |name: &str, ports: &str| {
            format!("[apps.{name}]\nimage = \"nginx\"\nhosts = [\"web1\"]\nports = {ports}\n")
        };
        std::fs::write(dir.path().join("env/dev.toml"), app("web", ports) + &app("api", "[\"9000:80\"]")).unwrap();
        load(dir.path())
    };
    let manifest = read("[8080, \"8081:80\"]").unwrap();
    let ports: Vec<(u16, u16)> = manifest.environments["dev"].apps["web"]
        .ports
        .iter()
        .map(|port| (port.host.get(), port.container.get()))
        .collect();
    assert_eq!(ports, [(8080, 8080), (8081, 80)]);
    // The host port is what is taken.
    assert_eq!(read("[\"9000:81\"]").unwrap_err()[0].code, "manifest.port_conflict");
    for bad in [
        "[0]",
        "[\"80\"]",
        "[\"0:80\"]",
        "[\"80:0\"]",
        "[\"+80:80\"]",
        "[\"80:80:80\"]",
        "[\"127.0.0.1:80:80\"]",
        "[\"65536:80\"]",
        "[\"80:80/udp\"]",
    ] {
        assert_eq!(read(bad).unwrap_err()[0].code, "manifest.invalid", "{bad}");
    }
}

#[test]
fn an_app_is_an_image_or_a_build_of_one_commit() {
    let commit = "0123456789abcdef0123456789abcdef01234567";
    let build = |git: &str, commit: &str, folder: &str| {
        let folder = if folder.is_empty() { String::new() } else { format!(", folder = \"{folder}\"") };
        format!("[apps.web]\nhosts = [\"web1\"]\nbuild = {{ git = \"{git}\", commit = \"{commit}\"{folder} }}\n")
    };
    let git = "https://github.com/acme/shop.git";
    for folder in ["", "web/app"] {
        assert!(load(repo(&build(git, commit, folder)).path()).is_ok(), "{folder}");
    }
    let refused = |text: &str, code: &str| {
        let errors = load(repo(text).path()).expect_err(text);
        assert_eq!(codes(&errors), [code], "{text}");
    };
    for git in [
        "http://github.com/a/b.git",
        "git@github.com:a/b.git",
        "https://github.com/a/b",
        "https://localhost/a/b.git",
        "https://u@github.com/a/b.git",
        "https://github.com:1/a/b.git",
        "https://github.com/a/b.git#main",
        "https://github.com/a/../b.git",
    ] {
        refused(&build(git, commit, ""), "manifest.value");
    }
    for commit in ["main", "v1.2", "0123456", &commit.to_uppercase()] {
        refused(&build(git, commit, ""), "manifest.value");
    }
    for folder in ["../x", "/etc", "-x", "a b", "a#b"] {
        refused(&build(git, commit, folder), "manifest.value");
    }
    refused("[apps.web]\nhosts = [\"web1\"]\n", "manifest.invalid");
    refused(&format!("{}image = \"nginx\"\n", build(git, commit, "")), "manifest.invalid");
    refused("[apps.web]\nhosts = [\"web1\"]\nimage = \"porthmos.invalid/shop/prod/web:1\"\n", "manifest.value");
}
