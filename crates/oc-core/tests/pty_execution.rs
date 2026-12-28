//! PTY 执行环境契约测试：真实终端输出、输入、缩放、终止、取消与 run_command 工具模式。

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::temp_root;
use oc_core::harness::{
    ExecutionEnvironment, ExecutionEnvironmentError, ExecutionMode, ExecutionRequest,
    HarnessSettings, InMemoryToolRegistry, MIN_PTY_CAPTURE_BYTES, NativeExecutionEnvironment,
    TerminalSize, ToolContext, ToolError, ToolRegistry,
};
use serde_json::json;
use tokio::sync::watch;

fn platform_command(marker: &str) -> (String, Vec<String>) {
    #[cfg(windows)]
    {
        (
            "cmd".to_owned(),
            vec!["/C".to_owned(), format!("echo {marker}")],
        )
    }
    #[cfg(not(windows))]
    {
        (
            "/bin/sh".to_owned(),
            vec!["-c".to_owned(), format!("printf '{marker}'")],
        )
    }
}

fn pty_request(program: String, args: Vec<String>, timeout_ms: u64) -> ExecutionRequest {
    ExecutionRequest {
        program,
        args,
        cwd: std::env::current_dir().expect("当前目录"),
        timeout_ms: Some(timeout_ms),
        mode: ExecutionMode::Pty(TerminalSize::default()),
        max_output_bytes: oc_core::harness::DEFAULT_PTY_CAPTURE_BYTES,
    }
}

#[tokio::test]
async fn native_pty_captures_output_and_accepts_resize() {
    let (program, args) = platform_command("PTY_OK");
    let environment = NativeExecutionEnvironment;
    let prepared = environment
        .prepare(pty_request(program, args, 10_000))
        .expect("准备 PTY 命令");
    let (_tx, cancel) = watch::channel(false);
    let handle = environment
        .spawn(prepared, cancel.clone())
        .await
        .expect("启动 PTY 命令");
    assert!(handle.is_pty());
    handle
        .resize(TerminalSize::new(100, 30).expect("合法尺寸"))
        .expect("PTY resize 应成功");
    let output = handle.wait(cancel).await.expect("PTY 命令应结束");
    eprintln!("pty output: {output:?}");
    assert!(output.success);
    assert!(
        output.stdout.contains("PTY_OK"),
        "PTY 输出应包含标记：{:?}",
        output.stdout
    );
}

fn stdin_command() -> (String, Vec<String>, &'static str) {
    #[cfg(windows)]
    {
        (
            "powershell.exe".to_owned(),
            vec![
                "-NoProfile".to_owned(),
                "-Command".to_owned(),
                "$line = [Console]::In.ReadLine(); [Console]::Out.WriteLine('GOT:' + $line)"
                    .to_owned(),
            ],
            "hello\r\n",
        )
    }
    #[cfg(not(windows))]
    {
        (
            "/bin/sh".to_owned(),
            vec![
                "-c".to_owned(),
                "read line; printf 'GOT:%s\\n' \"$line\"".to_owned(),
            ],
            "hello\n",
        )
    }
}

#[tokio::test]
async fn native_pty_accepts_stdin_input() {
    let (program, args, input) = stdin_command();
    let environment = NativeExecutionEnvironment;
    let prepared = environment
        .prepare(pty_request(program, args, 15_000))
        .expect("准备交互命令");
    let (_tx, cancel) = watch::channel(false);
    let mut handle = environment
        .spawn(prepared, cancel.clone())
        .await
        .expect("启动交互命令");
    handle
        .write_stdin(input.as_bytes())
        .await
        .expect("写入 PTY 输入");
    let output = handle.wait(cancel).await.expect("交互命令应结束");
    eprintln!("stdin output: {output:?}");
    assert!(output.success);
    assert!(
        output.stdout.contains("GOT:hello"),
        "PTY 输出应包含回显结果：{:?}",
        output.stdout
    );
}

fn long_running_command() -> (String, Vec<String>) {
    #[cfg(windows)]
    {
        (
            "cmd".to_owned(),
            vec!["/C".to_owned(), "ping -n 30 127.0.0.1 > nul".to_owned()],
        )
    }
    #[cfg(not(windows))]
    {
        (
            "/bin/sh".to_owned(),
            vec!["-c".to_owned(), "sleep 30".to_owned()],
        )
    }
}

#[tokio::test]
async fn native_pty_terminate_and_cancel_do_not_hang() {
    let environment = NativeExecutionEnvironment;
    let (program, args) = long_running_command();
    let prepared = environment
        .prepare(pty_request(program.clone(), args.clone(), 30_000))
        .expect("准备长命令");
    let (_tx, cancel) = watch::channel(false);
    let mut handle = environment
        .spawn(prepared, cancel.clone())
        .await
        .expect("启动长命令");
    handle.terminate().expect("终止 PTY 命令");
    let outcome = tokio::time::timeout(Duration::from_secs(5), handle.wait(cancel))
        .await
        .expect("terminate 后 wait 不应悬挂");
    if let Ok(output) = outcome {
        assert!(!output.success);
    }

    let prepared = environment
        .prepare(pty_request(program, args, 30_000))
        .expect("准备取消命令");
    let (cancel_tx, cancel) = watch::channel(false);
    let handle = environment
        .spawn(prepared, cancel.clone())
        .await
        .expect("启动待取消命令");
    cancel_tx.send(true).expect("发送取消");
    let result = tokio::time::timeout(Duration::from_secs(5), handle.wait(cancel))
        .await
        .expect("取消后 wait 不应悬挂");
    assert!(matches!(result, Err(ExecutionEnvironmentError::Cancelled)));
}

#[tokio::test]
async fn run_command_tool_supports_pty_and_validates_dimensions() {
    let root = temp_root("opencreative-pty-tool-test");
    let (_tx, cancel) = watch::channel(false);
    let context = ToolContext::new(
        &root,
        Arc::new(HarnessSettings::default()),
        cancel,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("创建工具上下文");
    let registry = InMemoryToolRegistry::builtin_code();
    let tool = registry.get("run_command").expect("run_command 已注册");
    let (program, args) = platform_command("PTY_TOOL");
    let output = tool
        .execute(
            &context,
            json!({"program": program.clone(), "args": args.clone(), "mode": "pty"}),
        )
        .await
        .expect("PTY 工具执行成功");
    assert!(!output.is_error);
    assert!(
        output.content.contains("PTY_TOOL"),
        "工具输出应包含 PTY 输出：{}",
        output.content
    );

    let invalid_cols = tool
        .execute(
            &context,
            json!({"program": program.clone(), "args": args.clone(), "mode": "pty", "cols": 0}),
        )
        .await
        .expect_err("非法列数应失败");
    assert!(matches!(invalid_cols, ToolError::InvalidArguments(_)));
    let pipe_cols = tool
        .execute(
            &context,
            json!({"program": program, "args": args, "cols": 80}),
        )
        .await
        .expect_err("pipe 模式传 cols 应失败");
    assert!(matches!(pipe_cols, ToolError::InvalidArguments(_)));
}

fn large_output_command() -> (String, Vec<String>) {
    #[cfg(windows)]
    {
        (
            "cmd".to_owned(),
            vec![
                "/C".to_owned(),
                "for /L %i in (1,1,300) do @echo 0123456789".to_owned(),
            ],
        )
    }
    #[cfg(not(windows))]
    {
        (
            "/bin/sh".to_owned(),
            vec![
                "-c".to_owned(),
                "i=0; while [ $i -lt 300 ]; do echo 0123456789; i=$((i+1)); done".to_owned(),
            ],
        )
    }
}

#[tokio::test]
async fn pty_capture_limit_truncates_output_with_visible_notice() {
    let root = temp_root("opencreative-pty-capture-test");
    let (_tx, cancel) = watch::channel(false);
    let settings = Arc::new(HarnessSettings {
        command_pty_max_capture_bytes: MIN_PTY_CAPTURE_BYTES,
        ..HarnessSettings::default()
    });
    let context = ToolContext::new(
        &root,
        settings,
        cancel,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("工具上下文");
    let tool = InMemoryToolRegistry::builtin_code()
        .get("run_command")
        .expect("run_command 已注册");
    let (program, args) = large_output_command();
    let output = tool
        .execute(
            &context,
            json!({"program": program, "args": args, "mode": "pty"}),
        )
        .await
        .expect("大输出 PTY 执行");
    assert!(!output.is_error);
    assert!(
        output.content.contains("PTY 输出已截断"),
        "应包含截断提示：{}",
        output.content
    );
}

fn terminal_env_command() -> (String, Vec<String>) {
    #[cfg(windows)]
    {
        (
            "cmd".to_owned(),
            vec!["/C".to_owned(), "echo %TERM% %COLORTERM%".to_owned()],
        )
    }
    #[cfg(not(windows))]
    {
        (
            "/bin/sh".to_owned(),
            vec![
                "-c".to_owned(),
                "printf '%s %s' \"$TERM\" \"$COLORTERM\"".to_owned(),
            ],
        )
    }
}

#[tokio::test]
async fn pty_injects_headless_terminal_environment() {
    let environment = NativeExecutionEnvironment;
    let (program, args) = terminal_env_command();
    let prepared = environment
        .prepare(pty_request(program, args, 10_000))
        .expect("准备环境命令");
    let (_tx, cancel) = watch::channel(false);
    let handle = environment
        .spawn(prepared, cancel.clone())
        .await
        .expect("启动环境命令");
    let output = handle.wait(cancel).await.expect("环境命令结束");
    assert!(output.success);
    assert!(
        output.stdout.contains("xterm-256color") && output.stdout.contains("truecolor"),
        "PTY 应注入终端环境：{:?}",
        output.stdout
    );
}

#[tokio::test]
async fn concurrent_pty_spawns_are_serialized_and_succeed() {
    let mut tasks = Vec::new();
    for index in 0..4 {
        tasks.push(tokio::spawn(async move {
            let environment = NativeExecutionEnvironment;
            let (program, args) = platform_command(&format!("PARALLEL_{index}"));
            let prepared = environment
                .prepare(pty_request(program, args, 10_000))
                .expect("准备并发命令");
            let (_tx, cancel) = watch::channel(false);
            let handle = environment
                .spawn(prepared, cancel.clone())
                .await
                .expect("并发启动 PTY");
            let output = handle.wait(cancel).await.expect("并发等待 PTY");
            (index, output)
        }));
    }
    for task in tasks {
        let (index, output) = task.await.expect("并发任务完成");
        assert!(
            output.stdout.contains(&format!("PARALLEL_{index}")),
            "并发 PTY 输出应包含标记：{:?}",
            output.stdout
        );
    }
}

#[tokio::test]
async fn blocked_pty_input_does_not_block_teardown() {
    let environment = NativeExecutionEnvironment;
    let (program, args) = long_running_command();
    let prepared = environment
        .prepare(pty_request(program, args, 30_000))
        .expect("准备阻塞输入命令");
    let (_tx, cancel) = watch::channel(false);
    let mut handle = environment
        .spawn(prepared, cancel.clone())
        .await
        .expect("启动阻塞输入命令");
    let input = vec![b'x'; 256 * 1024];
    tokio::time::timeout(Duration::from_secs(2), handle.write_stdin(&input))
        .await
        .expect("write_stdin 不应阻塞调用方")
        .expect("输入应入队");
    handle.terminate().expect("终止命令");
    let result = tokio::time::timeout(Duration::from_secs(5), handle.wait(cancel))
        .await
        .expect("终止后 wait 不应悬挂");
    if let Ok(output) = result {
        assert!(!output.success);
    }
}
