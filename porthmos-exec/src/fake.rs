use std::{
    collections::VecDeque,
    io::Cursor,
    sync::{Arc, Mutex, MutexGuard},
};

use async_trait::async_trait;
use tokio::io::AsyncWrite;

use crate::{Command, CommandOutput, CommandStream, Exec, ExecError, StreamEnd};

/// One call the fake received.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub command: Command,
    pub input: Vec<u8>,
}

type Responder = Box<dyn Fn(&Command) -> Result<CommandOutput, ExecError> + Send + Sync>;

#[derive(Default)]
struct State {
    responder: Option<Responder>,
    answers: VecDeque<Result<CommandOutput, ExecError>>,
    streams: VecDeque<Result<(Vec<u8>, StreamEnd), ExecError>>,
    calls: Vec<Call>,
}

/// Scripted answers for tests. With no responder, `push`ed answers are used in order and the last one
/// repeats; with none queued, every command succeeds with empty output.
// shortcut: the sink discards what is written to it (the call is still recorded); add capture when a test needs the bytes.
#[derive(Default)]
pub struct FakeExec {
    state: Mutex<State>,
}

impl FakeExec {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn push(&self, result: Result<CommandOutput, ExecError>) {
        self.state().answers.push_back(result);
    }

    pub fn respond_with(
        &self, responder: impl Fn(&Command) -> Result<CommandOutput, ExecError> + Send + Sync + 'static,
    ) {
        self.state().responder = Some(Box::new(responder));
    }

    /// Queues what the next `open_stream` yields: the bytes, then the end.
    pub fn push_stream(&self, output: Vec<u8>, end: StreamEnd) {
        self.state().streams.push_back(Ok((output, end)));
    }

    pub fn push_stream_failure(&self, error: ExecError) {
        self.state().streams.push_back(Err(error));
    }

    /// Every call so far, from `run`, `run_with_input`, `open_stream` and `open_sink`, in order.
    pub fn calls(&self) -> Vec<Call> {
        self.state().calls.clone()
    }
}

#[async_trait]
impl Exec for FakeExec {
    async fn run_with_input(&self, command: &Command, input: &[u8]) -> Result<CommandOutput, ExecError> {
        let mut state = self.state();
        state.calls.push(Call { command: command.clone(), input: input.to_vec() });
        if let Some(responder) = &state.responder {
            return responder(command);
        }
        let answer = if state.answers.len() > 1 { state.answers.pop_front() } else { state.answers.front().cloned() };
        answer.unwrap_or_else(|| Ok(CommandOutput::default()))
    }

    async fn open_stream(&self, command: &Command, input: &[u8]) -> Result<CommandStream, ExecError> {
        let mut state = self.state();
        state.calls.push(Call { command: command.clone(), input: input.to_vec() });
        let (bytes, end) = state
            .streams
            .pop_front()
            .unwrap_or_else(|| Ok((Vec::new(), StreamEnd { status: Some(0), ..Default::default() })))?;
        let (ended_tx, ended) = tokio::sync::oneshot::channel();
        let _ = ended_tx.send(end);
        Ok(CommandStream { output: Box::new(Cursor::new(bytes)), ended })
    }

    async fn open_sink(&self, command: &Command) -> Result<Box<dyn AsyncWrite + Send + Unpin>, ExecError> {
        self.state().calls.push(Call { command: command.clone(), input: Vec::new() });
        Ok(Box::new(tokio::io::sink()))
    }
}
