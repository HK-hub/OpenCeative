//! Windows 沙箱端到端测试：Job Object 进程树与 AppContainer 越界写入拒绝。
//!
//! 仅在 Windows 上编译；若宿主禁用 AppContainer（如受限容器环境），用例会
//! 明确失败而不是静默跳过，避免“测试通过但沙箱没生效”的假象。

#![cfg(windows)]

use std::path::PathBuf;
use std::process::Command;

fn helper() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_oc-sandbox-helper"))
}

fn temp_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{prefix}-{}", uuid_like()));
    std::fs::create_dir_all(&dir).expect("创建临时目录");
    dir
}

fn uuid_like() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or_default();
    format!("{}-{}", std::process::id(), nanos)
}

#[test]
fn job_object_helper_runs_child_and_returns_output() {
    let output = Command::new(helper())
        .arg("windows-job")
        .arg("--")
        .arg("cmd")
        .arg("/c")
        .arg("echo job-ok")
        .output()
        .expect("启动助手");
    assert!(
        output.status.success(),
        "助手应成功退出：{:?} {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("job-ok"), "应回传子进程输出：{stdout}");
}

#[test]
fn appcontainer_runs_allowed_command_and_blocks_outside_write() {
    let allowed = temp_dir("oc-ac-allowed");
    let outside = temp_dir("oc-ac-outside");
    let output = Command::new(helper())
        .arg("windows-appcontainer")
        .arg("--allow")
        .arg(&allowed)
        .arg("--")
        .arg("cmd")
        .arg("/c")
        .arg("echo ac-ok")
        .output()
        .expect("启动助手");
    assert!(
        output.status.success(),
        "AppContainer 内应能运行 cmd：{:?} {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("ac-ok"));

    let target = outside.join("pwn.txt");
    let script = format!("echo pwned > {}", target.display());
    let _ = Command::new(helper())
        .arg("windows-appcontainer")
        .arg("--allow")
        .arg(&allowed)
        .arg("--")
        .arg("cmd")
        .arg("/c")
        .arg(&script)
        .output()
        .expect("启动助手");
    assert!(
        !target.exists(),
        "AppContainer 不得写入未授权目录：{}",
        target.display()
    );
}

#[test]
fn appcontainer_can_write_inside_granted_directory() {
    let allowed = temp_dir("oc-ac-granted");
    let target = allowed.join("inside.txt");
    let script = format!("echo ok > {}", target.display());
    let output = Command::new(helper())
        .arg("windows-appcontainer")
        .arg("--allow")
        .arg(&allowed)
        .arg("--")
        .arg("cmd")
        .arg("/c")
        .arg(&script)
        .output()
        .expect("启动助手");
    assert!(
        output.status.success(),
        "授权目录内写入应成功：{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(target.exists(), "授权目录内应生成文件");
}
