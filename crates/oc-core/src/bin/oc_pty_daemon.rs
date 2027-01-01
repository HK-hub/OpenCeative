//! 独立终端守护进程入口：持有持久 PTY 会话并暴露本地行分隔 JSON 服务。

#![forbid(unsafe_code)]

use std::process::ExitCode;

use oc_core::harness::terminal_session::run_daemon;
use tokio::sync::watch;

const ARG_ENDPOINT: &str = "--endpoint";
const MISSING_ENDPOINT_MESSAGE: &str = "用法：oc-pty-daemon --endpoint <本地端点>";
const DAEMON_FAILED_PREFIX: &str = "oc-pty-daemon 运行失败：";

fn main() -> ExitCode {
    let endpoint = match parse_endpoint(std::env::args().skip(1)) {
        Some(endpoint) => endpoint,
        None => {
            eprintln!("{MISSING_ENDPOINT_MESSAGE}");
            return ExitCode::from(2);
        }
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("{DAEMON_FAILED_PREFIX}{error}");
            return ExitCode::FAILURE;
        }
    };
    let (_shutdown_tx, shutdown_rx) = watch::channel(false);
    match runtime.block_on(run_daemon(endpoint, shutdown_rx)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{DAEMON_FAILED_PREFIX}{error}");
            ExitCode::FAILURE
        }
    }
}

fn parse_endpoint(mut args: impl Iterator<Item = String>) -> Option<String> {
    while let Some(arg) = args.next() {
        if arg == ARG_ENDPOINT {
            return args.next().filter(|value| !value.trim().is_empty());
        }
    }
    None
}
