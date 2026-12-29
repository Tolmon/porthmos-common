//! Planning, applying and reverting, all through [`Exec`].

use porthmos_error::Error;
use porthmos_exec::{Command, CommandOutput, Exec, Privilege};
use porthmos_shell_risk::is_read_only;

use crate::{Blueprint, ErrorOutput, Step};

/// Which checks [`plan`] may run. Checks come from the file and run before there is a plan to approve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checks {
    /// Only checks that need no root and are known to only report. Otherwise nothing from the file runs.
    ReadOnly,
    /// The person has seen every check of this blueprint and allowed it.
    Approved,
}

/// One step of a plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedStep {
    /// The step, with the exact commands that will run.
    pub step: Step,
    /// Whether its check failed, so [`apply`] would run its action.
    pub needed: bool,
}

/// What [`apply`] would do. Only [`plan`] makes one, so what runs is what was planned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    steps: Vec<PlannedStep>,
}

impl Plan {
    /// Every step in order.
    pub fn steps(&self) -> &[PlannedStep] {
        &self.steps
    }

    /// Whether there is nothing to do.
    pub fn is_empty(&self) -> bool {
        self.steps.iter().all(|planned| !planned.needed)
    }
}

/// What happened to one step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing was run that changes the server.
    Unchanged,
    /// The action (or, in [`revert`], the reverse) ran and was confirmed.
    Changed,
    /// The step stopped the run. Its command may have changed part of the server.
    Failed(Error, ErrorOutput),
    /// [`revert`] only: the step changed something and says it cannot be undone.
    Irreversible,
    /// An earlier step failed.
    NotRun,
}

/// What [`apply`] or [`revert`] did, in the order it went through the steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    steps: Vec<(Step, Outcome)>,
}

impl Report {
    /// Each step's id and outcome.
    pub fn outcomes(&self) -> impl Iterator<Item = (&str, &Outcome)> {
        self.steps.iter().map(|(step, outcome)| (step.id.as_str(), outcome))
    }

    /// Whether any step was changed. A failed step is not counted: see [`Report::failure`].
    pub fn changed(&self) -> bool {
        self.steps.iter().any(|(_, outcome)| *outcome == Outcome::Changed)
    }

    /// The error that stopped the run.
    pub fn failure(&self) -> Option<&Error> {
        self.steps.iter().find_map(|(_, outcome)| match outcome {
            Outcome::Failed(error, _) => Some(error),
            _ => None,
        })
    }
}

/// Refuses anything but Debian and Ubuntu, then runs each step's check. Changes nothing, as far as the
/// checks keep their word.
pub async fn plan(exec: &dyn Exec, blueprint: &Blueprint, checks: Checks) -> Result<Plan, Error> {
    if checks == Checks::ReadOnly
        && let Some(step) = blueprint.steps().iter().find(|step| step.root || !is_read_only(&step.check))
    {
        return Err(Error::new("blueprint.check_needs_approval").affects(format!("step {} check", step.id)));
    }
    supported_system(exec).await?;
    let mut steps = Vec::with_capacity(blueprint.steps().len());
    for step in blueprint.steps() {
        let needed = !passes(exec, step, "check", &step.check).await.map_err(|stop| stop.0)?;
        steps.push(PlannedStep { step: step.clone(), needed });
    }
    Ok(Plan { steps })
}

/// Runs the needed steps in order and stops at the first failure. Each is checked again first, so
/// applying a plan twice changes nothing.
pub async fn apply(exec: &dyn Exec, plan: &Plan) -> Report {
    let mut steps = Vec::with_capacity(plan.steps.len());
    let mut failed = false;
    for PlannedStep { step, needed } in &plan.steps {
        let outcome = if failed {
            Outcome::NotRun
        } else if !needed {
            Outcome::Unchanged
        } else {
            apply_step(exec, step).await.unwrap_or_else(Outcome::from)
        };
        failed |= matches!(outcome, Outcome::Failed(..));
        steps.push((step.clone(), outcome));
    }
    Report { steps }
}

/// Undoes, last first, the steps `report` changed, and stops at the first failure. A failed step of
/// `report` is left as it is.
pub async fn revert(exec: &dyn Exec, report: &Report) -> Report {
    let mut steps = Vec::new();
    let mut failed = false;
    for (step, applied) in report.steps.iter().rev() {
        let outcome = if *applied != Outcome::Changed {
            Outcome::Unchanged
        } else if failed {
            Outcome::NotRun
        } else {
            match &step.reverse {
                Some(reverse) => revert_step(exec, step, reverse).await.unwrap_or_else(Outcome::from),
                None => Outcome::Irreversible,
            }
        };
        failed |= matches!(outcome, Outcome::Failed(..));
        steps.push((step.clone(), outcome));
    }
    Report { steps }
}

/// Why a step stopped: the error, and what its command said.
struct Stop(Error, ErrorOutput);

impl From<Error> for Stop {
    fn from(error: Error) -> Stop {
        Stop(error, ErrorOutput::default())
    }
}

impl From<Stop> for Outcome {
    fn from(Stop(error, output): Stop) -> Outcome {
        Outcome::Failed(error, output)
    }
}

async fn apply_step(exec: &dyn Exec, step: &Step) -> Result<Outcome, Stop> {
    if passes(exec, step, "check", &step.check).await? {
        return Ok(Outcome::Unchanged);
    }
    succeed(exec, step, "action", &step.action).await?;
    succeed(exec, step, "verify", &step.verify).await?;
    // Otherwise the next run would change the server again.
    let check = run(exec, step, "check", &step.check).await?;
    if check.status != Some(0) {
        return Err(failure("blueprint.check_still_fails", step, "check", &check));
    }
    Ok(Outcome::Changed)
}

async fn revert_step(exec: &dyn Exec, step: &Step, reverse: &str) -> Result<Outcome, Stop> {
    let reversed = succeed(exec, step, "reverse", reverse).await?;
    if passes(exec, step, "check", &step.check).await? {
        return Err(failure("blueprint.not_reverted", step, "reverse", &reversed));
    }
    Ok(Outcome::Changed)
}

fn failure(code: &'static str, step: &Step, key: &str, output: &CommandOutput) -> Stop {
    let error = Error::new(code).affects(format!("step {} {key}", step.id));
    Stop(error, ErrorOutput::new(&output.stderr))
}

/// Runs a command of `step`. No exit code at all is an error, not an answer.
async fn run(exec: &dyn Exec, step: &Step, key: &str, line: &str) -> Result<CommandOutput, Stop> {
    let privilege = if step.root { Privilege::Root } else { Privilege::Normal };
    let output = exec.run(&Command::shell(line).privilege(privilege)).await?;
    match output.status {
        Some(_) => Ok(output),
        None => Err(failure("blueprint.interrupted", step, key, &output)),
    }
}

/// True on exit 0.
async fn passes(exec: &dyn Exec, step: &Step, key: &str, line: &str) -> Result<bool, Stop> {
    Ok(run(exec, step, key, line).await?.status == Some(0))
}

async fn succeed(exec: &dyn Exec, step: &Step, key: &str, line: &str) -> Result<CommandOutput, Stop> {
    let output = run(exec, step, key, line).await?;
    if output.status == Some(0) { Ok(output) } else { Err(failure("blueprint.command_failed", step, key, &output)) }
}

async fn supported_system(exec: &dyn Exec) -> Result<(), Error> {
    let output = exec.run(&Command::new("cat").arg("/etc/os-release")).await?;
    let text = String::from_utf8_lossy(&output.stdout);
    let id = text.lines().find_map(|line| line.strip_prefix("ID="));
    match id.map(|id| id.trim().trim_matches(['"', '\''])) {
        Some("debian" | "ubuntu") if output.status == Some(0) => Ok(()),
        _ => Err(Error::new("blueprint.unsupported_system").affects("server").cause("not Debian or Ubuntu")),
    }
}
