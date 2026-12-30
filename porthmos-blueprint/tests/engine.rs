use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};

use porthmos_blueprint::{Blueprint, Checks, Outcome, apply, plan, revert};
use porthmos_exec::{CommandOutput, FakeExec, Invocation, Privilege};

const SAMPLE: &str = include_str!("../sample.toml");

const NOISE: &[u8] = b"\x1b[31mghp_0123456789012345678901234567890123456789\x1b(B\r\
DB_PASSWORD=hun\0ter2\n\xe2\x80\xaeE: no space\x07\n";

/// A fake Debian server: it remembers which steps are done. `broken` actions exit 1.
fn server(blueprint: &Blueprint, broken: &'static str) -> (Arc<FakeExec>, Arc<Mutex<BTreeSet<String>>>) {
    let done = Arc::new(Mutex::new(BTreeSet::new()));
    let (exec, state, steps) = (FakeExec::new(), done.clone(), blueprint.steps().to_vec());
    exec.respond_with(move |command| {
        let ok = |status| Ok(CommandOutput { status: Some(status), ..Default::default() });
        let Invocation::Shell(line) = &command.invocation else {
            return Ok(CommandOutput {
                stdout: b"NAME=x\nID=debian\n".to_vec(),
                status: Some(0),
                ..Default::default()
            });
        };
        let mut done = state.lock().unwrap();
        // Check and verify may be the same line, and both only ask.
        if let Some(step) = steps.iter().find(|step| step.check == *line || step.verify == *line) {
            return ok(u32::from(!done.contains(&step.id)));
        }
        if let Some(step) = steps.iter().find(|step| step.action == *line) {
            if step.id == broken {
                return Ok(CommandOutput { status: Some(1), stderr: NOISE.to_vec(), ..Default::default() });
            }
            done.insert(step.id.clone());
            return ok(0);
        }
        let step = steps.iter().find(|step| step.reverse.as_ref() == Some(line)).expect("an unknown command ran");
        done.remove(&step.id);
        ok(0)
    });
    (exec, done)
}

fn actions_run(exec: &FakeExec, blueprint: &Blueprint) -> usize {
    let is_action = |line: &String| blueprint.steps().iter().any(|step| step.action == *line);
    exec.calls().iter().filter(|call| matches!(&call.command.invocation, Invocation::Shell(l) if is_action(l))).count()
}

#[tokio::test]
async fn the_sample_plans_runs_and_then_changes_nothing() {
    let blueprint = Blueprint::parse(SAMPLE).unwrap();
    let (exec, _) = server(&blueprint, "");

    let first = plan(&*exec, &blueprint, Checks::Approved).await.unwrap();
    assert!(first.steps().iter().all(|planned| planned.needed));
    assert_eq!(actions_run(&exec, &blueprint), 0);
    let report = apply(&*exec, &first).await;
    assert!(report.changed() && report.failure().is_none(), "{report:?}");
    assert_eq!(actions_run(&exec, &blueprint), 3);
    assert!(exec.calls().iter().skip(1).all(|call| call.command.privilege == Privilege::Root));

    let second = plan(&*exec, &blueprint, Checks::Approved).await.unwrap();
    assert!(second.is_empty());
    assert!(!apply(&*exec, &second).await.changed());
    // Nor does the old plan applied again.
    assert!(!apply(&*exec, &first).await.changed());
    assert_eq!(actions_run(&exec, &blueprint), 3);
}

#[tokio::test]
async fn revert_undoes_what_changed_and_names_what_cannot_be() {
    let blueprint = Blueprint::parse(SAMPLE).unwrap();
    let (exec, done) = server(&blueprint, "");
    done.lock().unwrap().insert("curl".into());
    let planned = plan(&*exec, &blueprint, Checks::Approved).await.unwrap();
    let report = revert(&*exec, &apply(&*exec, &planned).await).await;
    let outcomes: Vec<_> = report.outcomes().collect();
    assert_eq!(
        outcomes,
        [
            ("curl", &Outcome::Unchanged),
            ("package-lists", &Outcome::Irreversible),
            ("state-directory", &Outcome::Changed),
        ]
    );
    // What was there before stays.
    assert_eq!(*done.lock().unwrap(), BTreeSet::from(["curl".into(), "package-lists".into()]));
}

#[tokio::test]
async fn a_failed_action_stops_the_run() {
    let blueprint = Blueprint::parse(SAMPLE).unwrap();
    let (exec, _) = server(&blueprint, "package-lists");
    let planned = plan(&*exec, &blueprint, Checks::Approved).await.unwrap();
    let report = apply(&*exec, &planned).await;
    let outcomes: Vec<_> = report.outcomes().map(|(_, outcome)| outcome).collect();
    assert_eq!(outcomes[0], &Outcome::Changed);
    assert!(matches!(outcomes[1], Outcome::Failed(error, _) if error.code == "blueprint.command_failed"));
    assert_eq!(outcomes[2], &Outcome::NotRun);
    let Outcome::Failed(error, output) = outcomes[1] else { unreachable!() };
    assert_eq!(output.text(), "[REDACTED:github_token]\nDB_PASSWORD=[REDACTED:secret_value]\nE: no space");
    let logged = format!("{report:?} {error} {error:?} {output:?}");
    assert!(!logged.contains("no space") && !logged.contains("REDACTED"), "{logged}");
    assert_eq!(actions_run(&exec, &blueprint), 2);
}

#[tokio::test]
async fn unapproved_checks_that_may_change_something_never_run() {
    let blueprint = Blueprint::parse(SAMPLE).unwrap();
    let exec = FakeExec::new();
    let error = plan(&*exec, &blueprint, Checks::ReadOnly).await.unwrap_err();
    assert_eq!(error.code, "blueprint.check_needs_approval");
    assert!(exec.calls().is_empty());
}

#[tokio::test]
async fn other_systems_and_lost_commands_are_refused() {
    let blueprint = Blueprint::parse(SAMPLE).unwrap();
    let exec = FakeExec::new();
    exec.push(Ok(CommandOutput { stdout: b"ID=fedora\n".to_vec(), status: Some(0), ..Default::default() }));
    let error = plan(&*exec, &blueprint, Checks::Approved).await.unwrap_err();
    assert_eq!(error.code, "blueprint.unsupported_system");
    assert_eq!(exec.calls().len(), 1);

    let exec = FakeExec::new();
    exec.push(Ok(CommandOutput { stdout: b"ID=\"ubuntu\"\n".to_vec(), status: Some(0), ..Default::default() }));
    exec.push(Ok(CommandOutput::default()));
    let error = plan(&*exec, &blueprint, Checks::Approved).await.unwrap_err();
    assert_eq!(error.code, "blueprint.interrupted");
}

#[test]
fn bad_input_is_refused_without_quoting_it() {
    let good = "format = 1\nname = \"a\"\nversion = 1\n[[steps]]\nid = \"s\"\ntitle = \"t\"\n\
                check = \"true\"\naction = \"true\"\nverify = \"true\"\nreverse = false\n";
    Blueprint::parse(good).unwrap();
    let step = &good[good.find("[[steps]]").unwrap()..];
    for (from, to, code) in [
        ("format = 1", "format = 2\nnew = 1", "blueprint.format_newer"),
        ("format = 1", "format = 0", "blueprint.invalid"),
        ("name = \"a\"", "name = \"../hunter2\"", "blueprint.name"),
        ("version = 1", "version = 0", "blueprint.invalid"),
        ("title = \"t\"", "title = \"t\"\nhunter2 = 1", "blueprint.invalid"),
        ("title = \"t\"", "title = \"a\\u202Eb\"", "blueprint.invalid"),
        ("title = \"t\"", "title = \"a\\u200Bb\"", "blueprint.invalid"),
        ("title = \"t\"", "title = \"a\\u2028b\"", "blueprint.invalid"),
        ("title = \"t\"", "title = \"a\\nb\"", "blueprint.invalid"),
        ("title = \"t\"", "title = \"a\\u3164b\"", "blueprint.invalid"),
        ("action = \"true\"", "action = \"  \"", "blueprint.command"),
        ("action = \"true\"", "action = \"true\\rhunter2\"", "blueprint.command"),
        ("action = \"true\"", "action = \"true\\u0000\"", "blueprint.command"),
        ("action = \"true\"", "action = \"echo \\u0430\"", "blueprint.command"),
        ("reverse = false", "reverse = true", "blueprint.invalid"),
        ("reverse = false\n", "", "blueprint.invalid"),
        ("check = \"true\"", "check = \"hunter2", "blueprint.syntax"),
    ] {
        let error = Blueprint::parse(&good.replace(from, to)).expect_err(to);
        assert_eq!(error.code, code, "{to}");
        assert!(!error.to_string().contains("hunter2"), "{error}");
    }
    assert_eq!(Blueprint::parse(&format!("{good}{step}")).unwrap_err().code, "blueprint.name");
    assert_eq!(Blueprint::parse(&"#".repeat(300_000)).unwrap_err().code, "blueprint.too_large");
}

#[tokio::test]
async fn an_output_is_bounded_and_keeps_its_end() {
    let text = "format = 1\nname = \"a\"\nversion = 1\n[[steps]]\nid = \"s\"\ntitle = \"t\"\n\
                check = \"test -f a\"\naction = \"false\"\nverify = \"true\"\nreverse = false\n";
    let blueprint = Blueprint::parse(text).unwrap();
    let exec = FakeExec::new();
    let answer = |status, stderr: String| {
        let stdout = b"ID=debian\n".to_vec();
        exec.push(Ok(CommandOutput { status: Some(status), stdout, stderr: stderr.into_bytes() }));
    };
    answer(0, String::new());
    answer(1, String::new());
    let planned = plan(&*exec, &blueprint, Checks::Approved).await.unwrap();
    // The fake repeats its last answer: this check is the plan's and then apply's.
    answer(1, format!("{}the end", "\u{3b1}".repeat(100_000)));
    let report = apply(&*exec, &planned).await;
    let Some((_, Outcome::Failed(_, output))) = report.outcomes().next() else { panic!("{report:?}") };
    assert!(output.text().len() <= 2048 && output.text().ends_with("the end"));
}

#[test]
fn titles_may_be_in_any_language() {
    for title in [
        "\u{395}\u{3b3}\u{3ba}\u{3b1}\u{3c4}\u{3ac}\u{3c3}\u{3c4}\u{3b1}\u{3c3}\u{3b7} curl",
        "curl \u{3092}\u{5c0e}\u{5165}",
        "\u{62a}\u{62b}\u{628}\u{64a}\u{62a}",
    ] {
        let text = SAMPLE.replace("Install curl", title);
        assert_eq!(Blueprint::parse(&text).unwrap().steps()[2].title, title);
    }
}

#[test]
fn credentials_are_refused_without_quoting_them() {
    let token = "ghp_0123456789012345678901234567890123456789";
    for (from, to) in [
        ("# never matches", format!("# {token}")),
        ("Install curl", format!("Install {token}")),
        ("apt-get install -y curl", "PGPASSWORD=hunter2 psql".to_owned()),
        ("apt-get install -y curl", "curl https://:hunter2@example.com".to_owned()),
    ] {
        let text = format!("# never matches\n{SAMPLE}").replace(from, &to);
        let error = Blueprint::parse(&text).unwrap_err();
        assert_eq!(error.code, "blueprint.plaintext_secret", "{to}");
        assert!(!format!("{error} {error:?}").contains("hunter2") && !error.to_string().contains(token));
    }
}

#[test]
fn the_docker_host_blueprint_loads_and_its_commands_are_sh() {
    let blueprint = Blueprint::parse(include_str!("../blueprints/docker-host.toml")).unwrap();
    assert_eq!(blueprint.steps().last().unwrap().id, "ssh-keys-only", "SSH must come last");
    #[cfg(unix)]
    for step in blueprint.steps() {
        for line in [&step.check, &step.action, &step.verify].into_iter().chain(&step.reverse) {
            let status = std::process::Command::new("sh").args(["-n", "-c", line]).status().unwrap();
            assert!(status.success(), "{}: {line}", step.id);
        }
    }
}

#[test]
fn the_security_updates_step_writes_checks_and_removes_the_same_file() {
    let blueprint = Blueprint::parse(include_str!("../blueprints/docker-host.toml")).unwrap();
    let step = blueprint.steps().iter().find(|step| step.id == "security-updates").unwrap();
    // The expected content is repeated in three commands; a drifted copy would break idempotence or revert.
    let want = |text: &str| text[..text.find("\nf=/etc/apt/").unwrap()].to_owned();
    assert_eq!(want(&step.action), want(&step.check));
    assert_eq!(want(step.reverse.as_deref().unwrap()), want(&step.check));
}

#[test]
fn the_reboot_window_step_checks_and_writes_the_same_files() {
    let blueprint = Blueprint::parse(include_str!("../blueprints/docker-host.toml")).unwrap();
    let step = blueprint.steps().iter().find(|step| step.id == "reboot-window").unwrap();
    let want = |text: &str, after: &str| text[..text.find(after).unwrap()].to_owned();
    assert_eq!(want(&step.action, "\nrefuse()"), want(&step.check, "\nif [ ! -e"));
}

/// The step's own parser of the settings file, run here on files of this user (so without the owner test).
#[cfg(target_os = "linux")]
#[test]
fn the_reboot_window_accepts_one_time_and_nothing_else() {
    let blueprint = Blueprint::parse(include_str!("../blueprints/docker-host.toml")).unwrap();
    let step = blueprint.steps().iter().find(|step| step.id == "reboot-window").unwrap();
    let start = step.check.find("window() {").unwrap();
    let window = &step.check[start..start + step.check[start..].find("\n}").unwrap() + 2];
    let window = window.replace("! -user root -o ", "").replace("/etc/porthmos", "\"$d\"");
    let run = |content: &str| {
        let script = format!(
            "d=$(mktemp -d) && f=$d/w && printf %s \"$1\" > $f && chmod 644 $f || exit 9\n{window}\nwindow; e=$?; rm -r $d; exit $e"
        );
        std::process::Command::new("sh").args(["-c", &script, "sh", content]).output().unwrap()
    };
    for good in ["00:00", "03:30\n", "19:59", "23:59\n"] {
        let output = run(good);
        assert!(output.status.success(), "{good:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), good.trim());
    }
    for bad in ["", "3:30", "24:00", "12:60", "03:30 ", " 03:30", "03:30\n\n", "03:30\r\n", "03:30-04:30", "now", "+5"]
    {
        assert!(!run(bad).status.success(), "{bad:?}");
    }
}

#[test]
fn the_caddy_blueprint_loads_and_its_commands_are_sh() {
    let blueprint = Blueprint::parse(include_str!("../blueprints/caddy.toml")).unwrap();
    #[cfg(unix)]
    for step in blueprint.steps() {
        for line in [&step.check, &step.action, &step.verify].into_iter().chain(&step.reverse) {
            let status = std::process::Command::new("sh").args(["-n", "-c", line]).status().unwrap();
            assert!(status.success(), "{}: {line}", step.id);
        }
    }
    // The Caddyfile is repeated in three commands; a drifted copy would break idempotence or revert.
    let step = blueprint.steps().iter().find(|step| step.id == "caddy-config").unwrap();
    let want = |text: &str| text[..text.find("\nf=/etc/caddy/Caddyfile").unwrap()].to_owned();
    assert_eq!(want(&step.action), want(&step.check));
    assert_eq!(want(step.reverse.as_deref().unwrap()), want(&step.check));
    // An installed server has version 1's file, which the action has to know to replace it.
    #[cfg(unix)]
    {
        let from = step.action.find("old=$(").unwrap() + "old=$(".len();
        let script = &step.action[from..from + step.action[from..].find(")\nrm -f").unwrap()];
        let out = std::process::Command::new("sh").args(["-c", script]).output().unwrap().stdout;
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "# Written by the Porthmos caddy blueprint. Add sites as files in /etc/caddy/sites/.\n\
             {\n\tservers {\n\t\tprotocols h1 h2\n\t}\n}\n:80 {\n\trespond 404\n}\nimport /etc/caddy/sites/*.caddy\n"
        );
    }
    // An installed server has version 1's file, which the action has to know to replace it.
    #[cfg(unix)]
    {
        let from = step.action.find("old=$(").unwrap() + "old=$(".len();
        let script = &step.action[from..from + step.action[from..].find(")\nrm -f").unwrap()];
        let out = std::process::Command::new("sh").args(["-c", script]).output().unwrap().stdout;
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "# Written by the Porthmos caddy blueprint. Add sites as files in /etc/caddy/sites/.\n\
             {\n\tservers {\n\t\tprotocols h1 h2\n\t}\n}\n:80 {\n\trespond 404\n}\nimport /etc/caddy/sites/*.caddy\n"
        );
    }
}
