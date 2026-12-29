//! The Exec boundary: a `Command` (what to run plus the privilege it needs) goes in, output comes out.
//! `LocalExec` runs on this machine, `FakeExec` scripts answers for tests. Remote implementations
//! (ssh) live in their own crates; this one knows nothing of ssh or any UI.

mod fake;
mod local;

use async_trait::async_trait;
use porthmos_error::Error;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::oneshot,
};

pub use fake::{Call, FakeExec, ScriptedStream};
pub use local::LocalExec;

/// Failures use the shared error shape directly, so there is nothing to convert.
pub type ExecError = Error;

macro_rules! codes {
    ($($(#[$doc:meta])* $name:ident = $code:literal,)*) => {
        /// The codes of an [`Exec`] failure. Match on [`ExecErrorCode::of`], not on the code's text.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum ExecErrorCode {
            $($(#[$doc])* $name,)*
        }

        impl ExecErrorCode {
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$name => $code,)* }
            }

            /// `None` for an error that did not come from running a command.
            pub fn of(error: &ExecError) -> Option<Self> {
                match &*error.code { $($code => Some(Self::$name),)* _ => None }
            }
        }
    };
}

codes! {
    /// The other side never started the command.
    NotRun = "exec.not_run",
    NotFound = "exec.not_found",
    SpawnFailed = "exec.spawn_failed",
    IoFailed = "exec.io_failed",
    SshChannelFailed = "exec.ssh_channel_failed",
    OutputTooLarge = "exec.output_too_large",
    RootUnsupported = "exec.root_unsupported",
    StreamUnsupported = "exec.stream_unsupported",
    SinkUnsupported = "exec.sink_unsupported",
}

/// What to run. Arguments are never joined into a shell line unless the caller used `Command::shell`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Invocation {
    Program {
        program: String,
        args: Vec<String>,
    },
    /// A line written by a person (a snippet, the agent's host command), run through a shell.
    Shell(String),
}

/// Declared by the caller, not guessed from the command text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Privilege {
    #[default]
    Normal,
    Root,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub invocation: Invocation,
    pub privilege: Privilege,
}

impl Command {
    /// Runs `program` directly with no shell.
    pub fn new(program: impl Into<String>) -> Self {
        Self {
            invocation: Invocation::Program { program: program.into(), args: Vec::new() },
            privilege: Privilege::Normal,
        }
    }

    /// The only way to get a shell: the caller says so, and owns the quoting of the line.
    pub fn shell(line: impl Into<String>) -> Self {
        Self { invocation: Invocation::Shell(line.into()), privilege: Privilege::Normal }
    }

    /// Adds an argument; a no-op on a shell line, whose text is the caller's alone.
    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        if let Invocation::Program { args, .. } = &mut self.invocation {
            args.push(arg.into());
        }
        self
    }

    pub fn privilege(mut self, privilege: Privilege) -> Self {
        self.privilege = privilege;
        self
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// `None` when the command ended without an exit code (killed by a signal).
    pub status: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamEnd {
    pub status: Option<u32>,
    pub stderr: Vec<u8>,
}

pub struct CommandStream {
    pub output: Box<dyn AsyncRead + Send + Unpin>,
    pub ended: oneshot::Receiver<StreamEnd>,
}

/// A non-zero exit is an `Ok` output, not an error.
#[async_trait]
pub trait Exec: Send + Sync {
    async fn run_with_input(&self, command: &Command, input: &[u8]) -> Result<CommandOutput, ExecError>;

    async fn run(&self, command: &Command) -> Result<CommandOutput, ExecError> {
        self.run_with_input(command, &[]).await
    }

    async fn open_stream(&self, _command: &Command, _input: &[u8]) -> Result<CommandStream, ExecError> {
        Err(unsupported(ExecErrorCode::StreamUnsupported))
    }

    async fn open_sink(&self, _command: &Command) -> Result<Box<dyn AsyncWrite + Send + Unpin>, ExecError> {
        Err(unsupported(ExecErrorCode::SinkUnsupported))
    }
}

fn unsupported(code: ExecErrorCode) -> Error {
    Error::new(code.as_str()).fix("exec.use_another_connection")
}

#[cfg(test)]
mod tests;
