use tokio::io::{AsyncReadExt, AsyncWriteExt};

use porthmos_error::Error;

use crate::*;

fn echo() -> Command {
    Command::shell("echo hello")
}

fn exit_with(code: u32) -> Command {
    Command::shell(format!("exit {code}"))
}

#[tokio::test]
async fn local_runs_a_shell_line() {
    let output = LocalExec.run(&echo()).await.unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "hello");
    assert_eq!(output.status, Some(0));
}

#[tokio::test]
async fn nonzero_exit_is_output_not_error() {
    let output = LocalExec.run(&exit_with(3)).await.unwrap();
    assert_eq!(output.status, Some(3));
}

#[tokio::test]
async fn arguments_are_not_interpreted_by_a_shell() {
    // Program form: the argument stays one argument. `cmd` has no such program form, so unix only.
    if cfg!(unix) {
        let command = Command::new("echo").arg("$HOME; echo injected");
        let output = LocalExec.run(&command).await.unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "$HOME; echo injected");
    }
}

#[tokio::test]
async fn missing_command_has_the_error_shape() {
    let error = LocalExec.run(&Command::new("porthmos-no-such-program")).await.unwrap_err();
    assert_eq!(error.code, "exec.not_found");
    assert_eq!(error.affects, "porthmos-no-such-program");
    assert_eq!(error.fix.as_deref(), Some("exec.check_command"));
    assert!(error.cause.is_some());
}

#[tokio::test]
async fn root_is_refused_locally() {
    let error = LocalExec.run(&echo().privilege(Privilege::Root)).await.unwrap_err();
    assert_eq!(error.code, "exec.root_unsupported");
}

#[cfg(unix)]
#[tokio::test]
async fn local_feeds_input() {
    let output = LocalExec.run_with_input(&Command::new("cat"), b"piped").await.unwrap();
    assert_eq!(output.stdout, b"piped");
}

#[cfg(unix)]
#[tokio::test]
async fn local_streams_output_then_reports_the_end() {
    let command = Command::shell("echo out; echo err >&2; exit 2");
    let mut stream = LocalExec.open_stream(&command, &[]).await.unwrap();
    let mut text = String::new();
    stream.output.read_to_string(&mut text).await.unwrap();
    assert_eq!(text.trim(), "out");
    let end = stream.ended.await.unwrap();
    assert_eq!(end.status, Some(2));
    assert_eq!(String::from_utf8_lossy(&end.stderr).trim(), "err");
}

#[cfg(unix)]
#[tokio::test]
async fn local_sink_reaches_the_command() {
    let dir = std::env::temp_dir().join(format!("porthmos-exec-sink-{}", std::process::id()));
    let command = Command::new("tee").arg(dir.to_string_lossy());
    let mut sink = LocalExec.open_sink(&command).await.unwrap();
    sink.write_all(b"written").await.unwrap();
    drop(sink);
    for _ in 0..100 {
        if std::fs::read(&dir).is_ok_and(|bytes| bytes == b"written") {
            std::fs::remove_file(&dir).unwrap();
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the command never received the data");
}

#[tokio::test]
async fn fake_records_calls_with_privilege_and_input() {
    let fake = FakeExec::new();
    fake.run(&echo()).await.unwrap();
    let root = Command::new("systemctl").arg("restart").arg("nginx").privilege(Privilege::Root);
    fake.run_with_input(&root, b"in").await.unwrap();
    fake.open_sink(&echo()).await.unwrap();
    let calls = fake.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].command.privilege, Privilege::Normal);
    assert_eq!(calls[1], Call { command: root, input: b"in".to_vec() });
}

#[tokio::test]
async fn fake_answers_in_order_and_repeats_the_last() {
    let fake = FakeExec::new();
    fake.push(Ok(CommandOutput { stdout: b"one".to_vec(), ..Default::default() }));
    fake.push(Err(Error::new("test.failed")));
    assert_eq!(fake.run(&echo()).await.unwrap().stdout, b"one");
    assert_eq!(fake.run(&echo()).await.unwrap_err().code, "test.failed");
    assert_eq!(fake.run(&echo()).await.unwrap_err().code, "test.failed");
}

#[tokio::test]
async fn fake_stream_yields_script() {
    let fake = FakeExec::new();
    fake.push_stream(b"abc".to_vec(), StreamEnd { status: Some(1), stderr: b"e".to_vec() });
    let mut stream = fake.open_stream(&echo(), &[]).await.unwrap();
    let mut bytes = Vec::new();
    stream.output.read_to_end(&mut bytes).await.unwrap();
    assert_eq!(bytes, b"abc");
    assert_eq!(stream.ended.await.unwrap().status, Some(1));
}

#[tokio::test]
async fn default_stream_and_sink_are_unsupported() {
    struct Bare;
    #[async_trait::async_trait]
    impl Exec for Bare {
        async fn run_with_input(&self, _: &Command, _: &[u8]) -> Result<CommandOutput, ExecError> {
            Ok(CommandOutput::default())
        }
    }
    assert_eq!(Bare.open_stream(&echo(), &[]).await.err().unwrap().code, "exec.stream_unsupported");
    assert_eq!(Bare.open_sink(&echo()).await.err().unwrap().code, "exec.sink_unsupported");
}
