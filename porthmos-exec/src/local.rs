use std::{io::ErrorKind, process::Stdio};

use async_trait::async_trait;
use porthmos_error::Error;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    process::{Child, Command as Process},
};

use crate::{Command, CommandOutput, CommandStream, Exec, ExecError, ExecErrorCode, Invocation, Privilege, StreamEnd};

/// Runs commands on this machine.
// shortcut: Root is refused, not wrapped in sudo; decide how local elevation works when a caller needs it.
#[derive(Clone, Copy, Debug, Default)]
pub struct LocalExec;

fn process(command: &Command) -> Result<Process, ExecError> {
    if command.privilege == Privilege::Root {
        return Err(Error::new(ExecErrorCode::RootUnsupported.as_str())
            .affects(describe(command))
            .fix("exec.run_as_root_yourself"));
    }
    let mut process = match &command.invocation {
        Invocation::Program { program, args } => {
            let mut process = Process::new(program);
            process.args(args);
            process
        }
        Invocation::Shell(line) => {
            let (shell, flag) = if cfg!(windows) { ("cmd", "/C") } else { ("sh", "-c") };
            let mut process = Process::new(shell);
            process.arg(flag).arg(line);
            process
        }
    };
    process.stdin(Stdio::piped());
    Ok(process)
}

/// Names the command in `affects`: the program, never its arguments (they may hold secrets).
fn describe(command: &Command) -> String {
    match &command.invocation {
        Invocation::Program { program, .. } => program.clone(),
        Invocation::Shell(_) => "shell line".to_string(),
    }
}

fn spawn_error(command: &Command, error: std::io::Error) -> Error {
    let code = if error.kind() == ErrorKind::NotFound { ExecErrorCode::NotFound } else { ExecErrorCode::SpawnFailed };
    Error::new(code.as_str()).cause(error).affects(describe(command)).fix("exec.check_command")
}

fn io_error(command: &Command, error: std::io::Error) -> Error {
    Error::new(ExecErrorCode::IoFailed.as_str()).cause(error).affects(describe(command))
}

fn status(status: std::process::ExitStatus) -> Option<u32> {
    status.code().map(|code| code as u32)
}

async fn read_all(mut reader: impl AsyncRead + Unpin) -> Vec<u8> {
    let mut bytes = Vec::new();
    let _ = reader.read_to_end(&mut bytes).await;
    bytes
}

/// Writes `input` and closes stdin; a command that exits without reading it is not a failure.
async fn feed(child: &mut Child, input: &[u8]) {
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input).await;
    }
}

#[async_trait]
impl Exec for LocalExec {
    async fn run_with_input(&self, command: &Command, input: &[u8]) -> Result<CommandOutput, ExecError> {
        let mut child = process(command)?
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| spawn_error(command, error))?;
        let stdout = tokio::spawn(read_all(child.stdout.take().expect("stdout is piped")));
        let stderr = tokio::spawn(read_all(child.stderr.take().expect("stderr is piped")));
        feed(&mut child, input).await;
        let exit = child.wait().await.map_err(|error| io_error(command, error))?;
        Ok(CommandOutput {
            stdout: stdout.await.unwrap_or_default(),
            stderr: stderr.await.unwrap_or_default(),
            status: status(exit),
        })
    }

    async fn open_stream(&self, command: &Command, input: &[u8]) -> Result<CommandStream, ExecError> {
        let mut child = process(command)?
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| spawn_error(command, error))?;
        let output = child.stdout.take().expect("stdout is piped");
        let stderr = tokio::spawn(read_all(child.stderr.take().expect("stderr is piped")));
        feed(&mut child, input).await;
        let (ended_tx, ended) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let mut ended_tx = ended_tx;
            tokio::select! {
                // Nobody is waiting for the end any more: dropping `child` kills the command.
                () = ended_tx.closed() => {}
                exit = child.wait() => {
                    let stderr = stderr.await.unwrap_or_default();
                    let _ = ended_tx.send(StreamEnd { status: exit.ok().and_then(status), stderr });
                }
            }
        });
        Ok(CommandStream { output: Box::new(output), ended })
    }

    async fn open_sink(&self, command: &Command) -> Result<Box<dyn AsyncWrite + Send + Unpin>, ExecError> {
        // Not killed on drop: the caller drops the sink to close stdin, and the command then finishes.
        let mut child = process(command)?
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| spawn_error(command, error))?;
        Ok(Box::new(child.stdin.take().expect("stdin is piped")))
    }
}
