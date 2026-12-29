use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};

use porthmos_blueprint::{Blueprint, Checks, Outcome, apply, plan, revert};
use porthmos_exec::{CommandOutput, FakeExec, Invocation, Privilege};

const SAMPLE: &str = include_str!("../sample.toml");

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
                return ok(1);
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
            ("package-lists", &Outcome::Irreversible),
            ("state-directory", &Outcome::Changed),
            ("curl", &Outcome::Unchanged),
        ]
    );
    // What was there before stays.
    assert_eq!(*done.lock().unwrap(), BTreeSet::from(["curl".into(), "package-lists".into()]));
}

#[tokio::test]
async fn a_failed_action_stops_the_run() {
    let blueprint = Blueprint::parse(SAMPLE).unwrap();
    let (exec, _) = server(&blueprint, "state-directory");
    let planned = plan(&*exec, &blueprint, Checks::Approved).await.unwrap();
    let report = apply(&*exec, &planned).await;
    let outcomes: Vec<_> = report.outcomes().map(|(_, outcome)| outcome).collect();
    assert_eq!(outcomes[0], &Outcome::Changed);
    assert!(matches!(outcomes[1], Outcome::Failed(error) if error.code == "blueprint.command_failed"));
    assert_eq!(outcomes[2], &Outcome::NotRun);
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
