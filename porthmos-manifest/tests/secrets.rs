//! The security boundary: a manifest repository never holds a plaintext secret, and no error echoes one.

mod common;

use common::{codes, repo};
use porthmos_manifest::load;

const PLAINTEXT: &str = "manifest.plaintext_secret";

fn app(tail: &str) -> String {
    format!("[apps.web]\nimage = \"shop:1\"\nhosts = [\"web1\"]\n{tail}\n")
}

#[track_caller]
fn rejected(env_file: &str, code: &str, secret: &str) {
    let dir = repo(env_file);
    let errors = load(dir.path()).expect_err("accepted");
    assert!(codes(&errors).contains(&code), "{errors:?}");
    assert!(!format!("{errors:?}").contains(secret), "the error echoes the value: {errors:?}");
}

#[test]
fn a_secret_looking_variable_needs_a_reference() {
    for name in ["DB_PASSWORD", "api_token", "SECRET_X", "AWS_ACCESS_KEY", "SMTP_PASS", "MY_CREDENTIAL", "PGPASSWD"] {
        rejected(&app(&format!("[apps.web.env]\n{name} = \"hunter2x\"")), PLAINTEXT, "hunter2x");
    }
}

#[test]
fn a_file_is_always_a_reference() {
    rejected(&app("[apps.web.files]\nharmless = \"hunter2x\""), PLAINTEXT, "hunter2x");
    rejected(&app("[apps.web.files]\nharmless = { plain = \"hunter2x\" }"), "manifest.invalid", "hunter2x");
}

#[test]
fn a_recognised_credential_is_rejected_anywhere_even_as_plain() {
    // Built here so that no token shape is committed to this repository.
    let token = format!("ghp_{}", "a1B2".repeat(9));
    let url = "postgres://u:hunter2x@db/x";
    let no_user = "redis://:hunter2x@cache";
    for secret in [token.as_str(), url, no_user] {
        for tail in [
            format!("[apps.web.env]\nHARMLESS = \"{secret}\""),
            format!("[apps.web.env]\nHARMLESS = {{ plain = \"{secret}\" }}"),
        ] {
            rejected(&app(&tail), PLAINTEXT, "hunter2x");
        }
    }
    rejected(&app(&format!("# was {token}")), PLAINTEXT, &token);
    rejected(&app(&format!("[apps.web.env]\n{token} = \"x\"")), PLAINTEXT, &token);
    rejected(&app("# password = hunter2x-9"), PLAINTEXT, "hunter2x");
    rejected(&app("[apps.web.env]\nOPTS = \"--password=hunter2x\""), PLAINTEXT, "hunter2x");
    // An escape in the TOML string does not hide the shape.
    let escaped = token.replacen('g', "\\u0067", 1);
    rejected(&app(&format!("[apps.web.env]\nA = \"{escaped}\"")), PLAINTEXT, &token);
    rejected("[apps.web]\nimage = \"u:hunter2x@registry/shop\"\nhosts = [\"web1\"]", "manifest.value", "hunter2x");
}

#[test]
fn blueprint_files_are_scanned_too() {
    let dir = repo("");
    std::fs::create_dir(dir.path().join("blueprints")).unwrap();
    std::fs::write(dir.path().join("blueprints/a.toml"), "password = \"hunter2x\"\n").unwrap();
    let errors = load(dir.path()).unwrap_err();
    assert_eq!(codes(&errors), [PLAINTEXT]);
}

#[test]
fn parse_and_type_errors_do_not_echo_the_file() {
    for tail in [
        "[apps.web.env]\nDB_PASSWORD = \"hunter2x",
        "ports = [\"hunter2x\"]",
        "ports = \"hunter2x\"",
        "[apps.web.env]\nA = { plain = 1, hunter2x = 2 }",
        "hunter2x = 1",
    ] {
        let errors = load(repo(&app(tail)).path()).unwrap_err();
        assert!(!format!("{errors:?}").contains("hunter2x"), "{errors:?}");
    }
}

#[test]
fn a_reference_must_be_whole_and_point_at_its_own_project_and_environment() {
    for reference in [
        "secret://shop/prod/db",
        "secret://other/dev/db",
        "secret://shop/dev/../db",
        "secret://shop/dev/db/x",
        "secret://shop/dev/",
        "x-secret://shop/dev/db",
        "secret://shop/dev/Hunter2x",
    ] {
        let tail = format!("[apps.web.env]\nDB_PASSWORD = \"{reference}\"");
        rejected(&app(&tail), "manifest.secret_ref", "Hunter2x");
    }
    rejected("[apps.web]\nimage = \"secret://shop/dev/db\"\nhosts = [\"web1\"]", "manifest.secret_ref", "/db");
}

#[test]
fn saving_a_plaintext_secret_leaves_the_file_alone() {
    let dir = repo(&app("[apps.web.env]\nA = \"1\""));
    let before = std::fs::read_to_string(dir.path().join("env/dev.toml")).unwrap();
    let mut file = porthmos_manifest::open(dir.path(), "env/dev.toml").unwrap();
    file["apps"]["web"]["env"]["DB_PASSWORD"] = porthmos_manifest::toml_edit::value("hunter2x");
    let errors = porthmos_manifest::save(dir.path(), "env/dev.toml", &file).unwrap_err();
    assert_eq!(codes(&errors), [PLAINTEXT]);
    assert_eq!(std::fs::read_to_string(dir.path().join("env/dev.toml")).unwrap(), before);
}
