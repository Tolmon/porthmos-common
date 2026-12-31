//! The `argocd` blueprint's own commands, run by `sh` with stand-ins for `k3s` and `curl`.
#![cfg(target_os = "linux")]

use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, process::Command};

use porthmos_blueprint::{ARGOCD, Blueprint, Step};

const SUM: &str = "4ef58c3726ada9932de025ac6891cf473e2aefacfbf4d70b63a44f287947094f";

fn steps() -> Vec<Step> {
    Blueprint::parse(ARGOCD).unwrap().steps().to_vec()
}

/// A directory with the stand-ins. `k3s` answers reads from files of its own and records what would change.
fn server(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("argocd-{name}"));
    _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("bin")).unwrap();
    let k3s = r#"case "$*" in
  *"get namespace"*) cat "$FAKE/namespace" 2>/dev/null ;;
  *"get crd"*) cat "$FAKE/crd" 2>/dev/null ;;
  *"get appproject"*) ;;
  *" delete "*) cat > "$FAKE/deleted" ;;
  *"create -f -"*) cat >> "$FAKE/created" ;;
  *apply*) echo "$*" >> "$FAKE/applied" ;;
esac
exit 0"#;
    for (command, body) in [("k3s", k3s), ("curl", r#"while [ "$1" != -o ]; do shift; done; echo other > "$2""#)] {
        let file = dir.join("bin").join(command);
        fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    }
    dir
}

/// Runs `script` with the server's paths moved into `dir`.
fn sh(dir: &std::path::Path, script: &str) -> (bool, String) {
    let script = script
        .replace("/usr/local/bin/k3s", "k3s")
        .replace("/etc/", &format!("{}/etc/", dir.display()))
        .replace("install -d -m 0755", "mkdir -p");
    let path = format!("{}:{}", dir.join("bin").display(), std::env::var("PATH").unwrap());
    let output = Command::new("sh").args(["-c", &script]).env("PATH", path).env("FAKE", dir).output().unwrap();
    (output.status.success(), String::from_utf8_lossy(&output.stderr).into_owned())
}

#[test]
fn the_commands_are_sh_and_every_copy_of_the_checksum_is_the_same() {
    for step in steps() {
        for line in [&step.check, &step.action, &step.verify].into_iter().chain(&step.reverse) {
            assert!(Command::new("sh").args(["-n", "-c", line]).status().unwrap().success(), "{}: {line}", step.id);
        }
    }
    let manifest = &steps()[0];
    assert!(manifest.check.contains(SUM) && steps()[1].reverse.as_deref().unwrap().contains(SUM));
    assert!(manifest.action.find(SUM).unwrap() < manifest.action.find("mv \"$t\"").unwrap());
}

#[test]
fn nothing_is_downloaded_without_k3s_and_a_wrong_download_is_not_kept() {
    let dir = server("download");
    let (done, said) = sh(&dir, &steps()[0].action);
    assert!(!done && said.contains("not a k3s server"), "{said}");
    assert!(!dir.join("etc").exists());
    fs::create_dir_all(dir.join("etc/systemd/system")).unwrap();
    fs::write(dir.join("etc/systemd/system/k3s.service"), "").unwrap();
    let (done, said) = sh(&dir, &steps()[0].action);
    assert!(!done && said.contains("does not match its pinned checksum"), "{said}");
    assert_eq!(fs::read_dir(dir.join("etc/porthmos/argocd")).unwrap().count(), 0);
}

#[test]
fn an_argo_cd_made_by_something_else_is_left_alone() {
    let install = &steps()[1].action;
    for (file, found) in [
        ("namespace", "argocd "),
        ("namespace", "argocd v0.1.0"),
        ("crd", "customresourcedefinition/applications.argoproj.io"),
    ] {
        let dir = server("foreign");
        fs::write(dir.join(file), found).unwrap();
        let (done, said) = sh(&dir, install);
        assert!(!done && said.contains("Refusing"), "{said}");
        assert!(!dir.join("applied").exists() && !dir.join("created").exists(), "{found}");
    }
    let dir = server("new");
    assert!(sh(&dir, install).0);
    assert!(fs::read_to_string(dir.join("created")).unwrap().contains("porthmos.dev/argocd: v3.6.7"));
    assert!(dir.join("applied").exists());
}

#[test]
fn reverting_never_deletes_a_type_a_setting_or_a_secret() {
    let dir = server("revert");
    let kinds = ["CustomResourceDefinition", "ServiceAccount", "ConfigMap", "Secret", "Deployment", "StatefulSet"];
    let manifest: String =
        kinds.iter().map(|kind| format!("---\napiVersion: v1\nkind: {kind}\nmetadata: {{}}\n")).collect();
    fs::create_dir_all(dir.join("etc/porthmos/argocd")).unwrap();
    fs::write(dir.join("etc/porthmos/argocd/core-install-v3.6.7.yaml"), manifest).unwrap();
    let reverse = steps()[1].reverse.clone().unwrap();
    let (done, said) = sh(&dir, &reverse);
    assert!(!done && said.contains("missing or changed"), "{said}");
    assert!(!dir.join("deleted").exists());
    let (done, said) = sh(&dir, &reverse.replace(&format!("echo \"{SUM}  $f\" | sha256sum -c --status"), "true"));
    assert!(done, "{said}");
    let deleted = fs::read_to_string(dir.join("deleted")).unwrap();
    let left: Vec<_> = deleted.lines().filter_map(|line| line.strip_prefix("kind: ")).collect();
    assert_eq!(left, ["ServiceAccount", "Deployment", "StatefulSet"]);
}
