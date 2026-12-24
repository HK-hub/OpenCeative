//! 验证 Core CLI 暴露 serve 子命令与必需参数。

#[test]
fn serve_help_lists_required_options() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_opencreative-core"))
        .args(["serve", "--help"])
        .output()
        .expect("CLI binary must run");
    assert!(output.status.success(), "serve --help must succeed");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("--endpoint"), "help must document endpoint");
    assert!(stdout.contains("--database"), "help must document database");
    assert!(stdout.contains("--token"), "help must document token");
}
