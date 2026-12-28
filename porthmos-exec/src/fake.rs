use std::{
    collections::VecDeque,
    pin::Pin,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

use async_trait::async_trait;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, DuplexStream, ReadBuf};

use crate::{Command, CommandOutput, CommandStream, Exec, ExecError, StreamEnd};

/// One call the fake received.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub command: Command,
    pub input: Vec<u8>,
}

/// A followed command: the chunks arrive in order, `delay` apart (none before the first), then `end`.
/// An empty last chunk with a long delay holds the stream open.
pub struct ScriptedStream {
    pub chunks: Vec<Vec<u8>>,
    pub delay: Option<Duration>,
    pub end: StreamEnd,
}

/// The reader handed to the caller; dropping it is how a test sees the stream was closed.
struct WatchedReader {
    inner: DuplexStream,
    dropped: Arc<AtomicBool>,
}

impl AsyncRead for WatchedReader {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl Drop for WatchedReader {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

type Responder = Box<dyn Fn(&Command, &[u8]) -> Result<CommandOutput, ExecError> + Send + Sync>;

#[derive(Default)]
struct State {
    responder: Option<Responder>,
    answers: VecDeque<Result<CommandOutput, ExecError>>,
    streams: VecDeque<Result<(ScriptedStream, Arc<AtomicBool>), ExecError>>,
    hang_next: bool,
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
        self.respond_with_input(move |command, _| responder(command));
    }

    /// Like `respond_with`, for callers that send their script on standard input.
    pub fn respond_with_input(
        &self, responder: impl Fn(&Command, &[u8]) -> Result<CommandOutput, ExecError> + Send + Sync + 'static,
    ) {
        self.state().responder = Some(Box::new(responder));
    }

    /// The next `run` or `run_with_input` is recorded and then never answers.
    pub fn hang(&self) {
        self.state().hang_next = true;
    }

    /// Queues what the next `open_stream` yields: the bytes, then the end.
    pub fn push_stream(&self, output: Vec<u8>, end: StreamEnd) {
        self.push_scripted_stream(ScriptedStream { chunks: vec![output], delay: None, end });
    }

    /// Like `push_stream`, in chunks over time. The flag turns true once the caller drops the output.
    pub fn push_scripted_stream(&self, stream: ScriptedStream) -> Arc<AtomicBool> {
        let dropped = Arc::new(AtomicBool::new(false));
        self.state().streams.push_back(Ok((stream, dropped.clone())));
        dropped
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
        let (hang, answer) = {
            let mut state = self.state();
            state.calls.push(Call { command: command.clone(), input: input.to_vec() });
            let hang = std::mem::take(&mut state.hang_next);
            let answer = if let Some(responder) = &state.responder {
                responder(command, input)
            } else {
                let queued =
                    if state.answers.len() > 1 { state.answers.pop_front() } else { state.answers.front().cloned() };
                queued.unwrap_or_else(|| Ok(CommandOutput::default()))
            };
            (hang, answer)
        };
        if hang {
            std::future::pending::<()>().await;
        }
        answer
    }

    async fn open_stream(&self, command: &Command, input: &[u8]) -> Result<CommandStream, ExecError> {
        let (script, dropped) = {
            let mut state = self.state();
            state.calls.push(Call { command: command.clone(), input: input.to_vec() });
            state.streams.pop_front().unwrap_or_else(|| {
                let end = StreamEnd { status: Some(0), ..Default::default() };
                Ok((ScriptedStream { chunks: Vec::new(), delay: None, end }, Arc::default()))
            })?
        };
        let (mut sink, inner) = tokio::io::duplex(64 * 1024);
        let (ended_tx, ended) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            for (index, chunk) in script.chunks.iter().enumerate() {
                if let (Some(delay), true) = (script.delay, index > 0) {
                    tokio::time::sleep(delay).await;
                }
                if sink.write_all(chunk).await.is_err() {
                    return;
                }
            }
            drop(sink);
            let _ = ended_tx.send(script.end);
        });
        Ok(CommandStream { output: Box::new(WatchedReader { inner, dropped }), ended })
    }

    async fn open_sink(&self, command: &Command) -> Result<Box<dyn AsyncWrite + Send + Unpin>, ExecError> {
        self.state().calls.push(Call { command: command.clone(), input: Vec::new() });
        Ok(Box::new(tokio::io::sink()))
    }
}
