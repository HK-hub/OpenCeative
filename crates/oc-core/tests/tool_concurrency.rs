//! 工具并发安全分类测试：默认能力边界与 `run_command` 保守只读 allowlist。

use oc_core::harness::Tool;
use oc_core::harness::tools::RunCommandTool;
use serde_json::{Value, json};

fn command_safe(arguments: Value) -> bool {
    RunCommandTool.concurrency_safe(&arguments)
}

#[test]
fn run_command_allows_simple_read_only_programs_and_commands() {
    for arguments in [
        json!({"program": "grep", "args": ["pattern", "README.md"]}),
        json!({"program": "cat", "args": ["README.md"]}),
        json!({"program": "tail", "args": ["-n", "10", "app.log"]}),
        json!({"program": "rg", "args": ["pattern", "."]}),
        json!({"command": "grep pattern README.md"}),
        json!({"command": "cat README.md"}),
        json!({"command": "tail -n 10 app.log"}),
        json!({"program": "cat", "args": ["README.md"], "mode": "pipe"}),
    ] {
        assert!(command_safe(arguments.clone()), "应允许并发：{arguments}");
    }
}

#[test]
fn run_command_rejects_mutating_or_unknown_programs() {
    for arguments in [
        json!({"program": "rm", "args": ["-rf", "x"]}),
        json!({"program": "git", "args": ["status"]}),
        json!({"program": "find", "args": ["."]}),
        json!({"program": "python", "args": ["-c", "print(1)"]}),
        json!({}),
        json!({"program": "cat", "command": "cat README.md"}),
        json!({"program": "cat", "args": "README.md"}),
        json!({"program": "/usr/bin/cat", "args": ["README.md"]}),
        json!({"program": "C:\\bin\\cat.exe", "args": ["README.md"]}),
    ] {
        assert!(!command_safe(arguments.clone()), "必须独占：{arguments}");
    }
}

#[test]
fn run_command_rejects_shell_syntax_and_stdin_or_pty() {
    for arguments in [
        json!({"command": "cat README.md | sh"}),
        json!({"command": "cat README.md; rm -rf ."}),
        json!({"command": "cat $HOME/secret"}),
        json!({"command": "cat $(evil)"}),
        json!({"command": "cat `evil`"}),
        json!({"command": "cat 'a b.txt'"}),
        json!({"command": "cat \"a b.txt\""}),
        json!({"command": "cat *.txt"}),
        json!({"command": "cat README.md > out.txt"}),
        json!({"command": "cat README.md && echo done"}),
        json!({"command": "cat README.md\nrm x"}),
        json!({"program": "cat", "args": ["README.md"], "mode": "pty"}),
        json!({"program": "cat", "args": ["README.md"], "mode": "unknown"}),
        json!({"program": "cat", "args": ["README.md"], "stdin": "data"}),
        json!({"program": "cat", "args": ["README.md"], "stdin": ""}),
    ] {
        assert!(
            !command_safe(arguments.clone()),
            "必须 fail-closed：{arguments}"
        );
    }
}

#[test]
fn run_command_rejects_dangerous_rg_flags() {
    for arguments in [
        json!({"program": "rg", "args": ["--pre", "sh", "pattern", "."]}),
        json!({"program": "rg", "args": ["--pre=sh", "pattern", "."]}),
        json!({"program": "rg", "args": ["--pre-glob", "*.txt", "pattern", "."]}),
        json!({"program": "rg", "args": ["--hostname-bin", "sh", "pattern", "."]}),
        json!({"program": "rg", "args": ["-z", "pattern", "."]}),
        json!({"program": "rg", "args": ["--search-zip", "pattern", "."]}),
        json!({"command": "rg --pre sh pattern ."}),
    ] {
        assert!(
            !command_safe(arguments.clone()),
            "危险 rg flag：{arguments}"
        );
    }
}

#[test]
fn invalid_json_arguments_are_not_concurrency_safe() {
    assert!(!RunCommandTool.concurrency_safe(&Value::Null));
    assert!(!RunCommandTool.concurrency_safe(&json!([])));
}
