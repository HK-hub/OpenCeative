//! `oc-sandbox-helper`：应用平台沙箱原语后 exec 目标命令。
//!
//! 用法：`oc-sandbox-helper linux [--write <PATH>]... [--network deny|allow] -- <PROGRAM> [ARGS...]`

use std::process::Command;

use oc_sandbox_native::args::{HelperArgsError, HelperMode, HelperNetwork, parse};

const EXIT_ARGS_ERROR: i32 = 2;
const EXIT_SANDBOX_ERROR: i32 = 3;

fn main() {
    let request = match parse(std::env::args().skip(1)) {
        Ok(request) => request,
        Err(error) => exit_with_args_error(error),
    };
    match request.mode {
        HelperMode::Linux => apply_linux(&request.write_paths, request.network),
    }
    exec(request.program, request.program_args);
}

#[cfg(target_os = "linux")]
fn apply_linux(write_paths: &[String], network: HelperNetwork) {
    if let Err(error) = oc_sandbox_native::landlock_apply::apply(write_paths) {
        eprintln!("oc-sandbox-helper: {error}");
        std::process::exit(EXIT_SANDBOX_ERROR);
    }
    if let Err(error) = oc_sandbox_native::seccomp_apply::apply(network == HelperNetwork::Deny) {
        eprintln!("oc-sandbox-helper: {error}");
        std::process::exit(EXIT_SANDBOX_ERROR);
    }
}

#[cfg(not(target_os = "linux"))]
fn apply_linux(_write_paths: &[String], _network: HelperNetwork) {
    eprintln!("oc-sandbox-helper: 当前平台不支持 Linux 内核沙箱");
    std::process::exit(EXIT_SANDBOX_ERROR);
}

#[cfg(unix)]
fn exec(program: String, args: Vec<String>) -> ! {
    use std::os::unix::process::CommandExt;
    let error = Command::new(&program).args(&args).exec();
    eprintln!("oc-sandbox-helper: 无法启动 {program}: {error}");
    std::process::exit(EXIT_SANDBOX_ERROR);
}

#[cfg(not(unix))]
fn exec(program: String, args: Vec<String>) -> ! {
    match Command::new(&program).args(&args).status() {
        Ok(status) => std::process::exit(status.code().unwrap_or(EXIT_SANDBOX_ERROR)),
        Err(error) => {
            eprintln!("oc-sandbox-helper: 无法启动 {program}: {error}");
            std::process::exit(EXIT_SANDBOX_ERROR);
        }
    }
}

fn exit_with_args_error(error: HelperArgsError) -> ! {
    eprintln!("oc-sandbox-helper: {error}");
    std::process::exit(EXIT_ARGS_ERROR);
}
