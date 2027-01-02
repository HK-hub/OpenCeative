//! `oc-sandbox-helper`：应用平台沙箱原语后 exec 目标命令。
//!
//! 用法：
//! - `oc-sandbox-helper linux [--write <PATH>]... [--network deny|allow] -- <PROGRAM> [ARGS...]`
//! - `oc-sandbox-helper windows-job -- <PROGRAM> [ARGS...]`
//! - `oc-sandbox-helper windows-appcontainer [--allow <PATH>]... -- <PROGRAM> [ARGS...]`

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
        HelperMode::WindowsJob => {
            // Job 句柄必须在子进程运行期间保持打开，否则 KILL_ON_JOB_CLOSE
            // 会在句柄释放时立刻终结当前进程。
            #[cfg(windows)]
            let _job = apply_windows_job();
            #[cfg(not(windows))]
            apply_windows_job();
            exec(request.program, request.program_args);
        }
        HelperMode::WindowsAppContainer => apply_windows_appcontainer(
            &request.allow_paths,
            &request.program,
            &request.program_args,
        ),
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

#[cfg(windows)]
fn apply_windows_job() -> oc_sandbox_native::windows::job::JobHandle {
    let job = oc_sandbox_native::windows::job::JobHandle::kill_on_close().unwrap_or_else(|error| {
        eprintln!("oc-sandbox-helper: Job Object 初始化失败：{error}");
        std::process::exit(EXIT_SANDBOX_ERROR);
    });
    if let Err(error) = job.assign_current_process() {
        eprintln!("oc-sandbox-helper: 加入 Job Object 失败：{error}");
        std::process::exit(EXIT_SANDBOX_ERROR);
    }
    job
}

#[cfg(not(windows))]
fn apply_windows_job() {
    eprintln!("oc-sandbox-helper: 当前平台不支持 Windows Job Object");
    std::process::exit(EXIT_SANDBOX_ERROR);
}

#[cfg(windows)]
fn apply_windows_appcontainer(allow_paths: &[String], program: &str, args: &[String]) {
    let sid = match oc_sandbox_native::windows::appcontainer::ensure_profile() {
        Ok(sid) => sid,
        Err(error) => {
            eprintln!("oc-sandbox-helper: {error}");
            std::process::exit(EXIT_SANDBOX_ERROR);
        }
    };
    let sid_text = match oc_sandbox_native::windows::appcontainer::sid_string(&sid) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("oc-sandbox-helper: {error}");
            std::process::exit(EXIT_SANDBOX_ERROR);
        }
    };
    for path in allow_paths {
        if let Err(error) = oc_sandbox_native::windows::appcontainer::grant_directory(
            std::path::Path::new(path),
            &sid_text,
        ) {
            eprintln!("oc-sandbox-helper: {error}");
            std::process::exit(EXIT_SANDBOX_ERROR);
        }
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    match oc_sandbox_native::windows::appcontainer::spawn_and_wait(&sid, program, args, &cwd) {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("oc-sandbox-helper: {error}");
            std::process::exit(EXIT_SANDBOX_ERROR);
        }
    }
}

#[cfg(not(windows))]
fn apply_windows_appcontainer(_allow_paths: &[String], _program: &str, _args: &[String]) {
    eprintln!("oc-sandbox-helper: 当前平台不支持 Windows AppContainer");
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
