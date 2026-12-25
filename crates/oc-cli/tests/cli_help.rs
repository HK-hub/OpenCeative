//! 验证 Core CLI 子命令帮助信息，以及配置中心 CLI 的端到端读写行为。

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value;

const BINARY: &str = env!("CARGO_BIN_EXE_opencreative-core");
const SEED_EXECUTION_KEY: &str = "execution.environment";
const SEED_CREDENTIAL_KEY: &str = "provider.openai.api_key";

fn temp_database() -> PathBuf {
    let root = std::env::temp_dir().join(format!("opencreative-cli-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).expect("临时目录必须可创建");
    root.join("core.db")
}

fn run_cli(args: &[&str]) -> Output {
    Command::new(BINARY)
        .args(args)
        .output()
        .expect("CLI binary must run")
}

fn stdout_json(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "命令应成功，stderr：{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("stdout 必须是合法 JSON")
}

#[test]
fn serve_help_lists_required_options() {
    let output = run_cli(&["serve", "--help"]);
    assert!(output.status.success(), "serve --help must succeed");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("--endpoint"), "help must document endpoint");
    assert!(stdout.contains("--database"), "help must document database");
    assert!(stdout.contains("--token"), "help must document token");
    assert!(stdout.contains("--model"), "help must document model");
    assert!(stdout.contains("--base-url"), "help must document base URL");
}

#[test]
fn top_level_help_lists_serve_and_config() {
    let output = run_cli(&["--help"]);
    assert!(output.status.success(), "--help 应成功");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("serve"), "顶层帮助应包含 serve");
    assert!(stdout.contains("config"), "顶层帮助应包含 config");
}

#[test]
fn config_help_lists_all_subcommands() {
    let output = run_cli(&["config", "--help"]);
    assert!(output.status.success(), "config --help 应成功");
    let stdout = String::from_utf8_lossy(&output.stdout);
    for subcommand in ["list", "get", "set", "unset", "history"] {
        assert!(
            stdout.contains(subcommand),
            "config 帮助应包含子命令 {subcommand}"
        );
    }
}

#[test]
fn config_list_supports_category_and_tag_filters() {
    let database = temp_database();
    let database_arg = database.to_string_lossy().into_owned();

    let all = stdout_json(&run_cli(&["config", "list", "--database", &database_arg]));
    let definitions = all.as_array().expect("list 输出必须是数组");
    assert!(
        definitions
            .iter()
            .any(|definition| definition["config_key"] == SEED_EXECUTION_KEY),
        "默认配置目录应包含 execution.environment"
    );
    let environment = definitions
        .iter()
        .find(|definition| definition["config_key"] == SEED_EXECUTION_KEY)
        .expect("execution.environment 定义存在");
    assert_eq!(environment["default_value"], "native");
    assert_eq!(environment["category"], "execution");

    let execution = stdout_json(&run_cli(&[
        "config",
        "list",
        "--database",
        &database_arg,
        "--category",
        "execution",
    ]));
    let execution_definitions = execution.as_array().expect("分类过滤输出数组");
    assert!(!execution_definitions.is_empty());
    assert!(
        execution_definitions
            .iter()
            .all(|definition| definition["category"] == "execution")
    );

    let credential = stdout_json(&run_cli(&[
        "config",
        "list",
        "--database",
        &database_arg,
        "--tag",
        "credential",
    ]));
    let credential_definitions = credential.as_array().expect("标签过滤输出数组");
    assert!(
        credential_definitions
            .iter()
            .any(|definition| definition["config_key"] == SEED_CREDENTIAL_KEY)
    );
    assert!(
        credential_definitions
            .iter()
            .all(|definition| definition["is_secret_ref"] == true)
    );
}

#[test]
fn config_set_get_history_and_unset_roundtrip() {
    let database = temp_database();
    let database_arg = database.to_string_lossy().into_owned();
    let base = ["--database", database_arg.as_str()];

    let mut set_args = vec!["config", "set", SEED_EXECUTION_KEY, "sandboxed"];
    set_args.extend(base);
    set_args.extend([
        "--scope",
        "user",
        "--actor",
        "cli-test",
        "--reason",
        "首次切换",
    ]);
    let stored = stdout_json(&run_cli(&set_args));
    assert_eq!(stored["value"], "sandboxed");
    assert_eq!(stored["scope_type"], "user");
    assert_eq!(stored["version"], 1);

    let mut get_args = vec!["config", "get", SEED_EXECUTION_KEY];
    get_args.extend(base);
    let resolved = stdout_json(&run_cli(&get_args));
    assert_eq!(resolved["value"], "sandboxed");
    assert_eq!(resolved["source_scope_type"], "user");
    assert_eq!(resolved["source_version"], 1);

    let mut update_args = vec!["config", "set", SEED_EXECUTION_KEY, "native"];
    update_args.extend(base);
    update_args.extend([
        "--scope",
        "user",
        "--expected-version",
        "1",
        "--actor",
        "cli-test",
    ]);
    let updated = stdout_json(&run_cli(&update_args));
    assert_eq!(updated["value"], "native");
    assert_eq!(updated["version"], 2);

    let mut conflict_args = vec!["config", "set", SEED_EXECUTION_KEY, "sandboxed"];
    conflict_args.extend(base);
    conflict_args.extend(["--scope", "user", "--expected-version", "1"]);
    let conflict = run_cli(&conflict_args);
    assert!(!conflict.status.success(), "过期版本必须失败");
    let conflict_stderr = String::from_utf8_lossy(&conflict.stderr);
    assert!(
        conflict_stderr.contains("VersionConflict"),
        "应返回版本冲突错误，实际：{conflict_stderr}"
    );

    let mut history_args = vec!["config", "history", SEED_EXECUTION_KEY];
    history_args.extend(base);
    let history = stdout_json(&run_cli(&history_args));
    let entries = history.as_array().expect("history 输出数组");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["actor"], "cli-test");
    assert_eq!(entries[0]["new_value"], "native");
    assert_eq!(entries[0]["old_value"], "sandboxed");
    assert_eq!(entries[0]["reason"], Value::Null);
    assert_eq!(entries[1]["reason"], "首次切换");
    assert_eq!(entries[1]["old_value"], Value::Null);
    assert_eq!(entries[1]["new_value"], "sandboxed");

    let mut unset_args = vec!["config", "unset", SEED_EXECUTION_KEY];
    unset_args.extend(base);
    unset_args.extend(["--scope", "user"]);
    let removed = stdout_json(&run_cli(&unset_args));
    assert_eq!(removed["removed"], true);

    let mut get_after_unset = vec!["config", "get", SEED_EXECUTION_KEY];
    get_after_unset.extend(base);
    let fallback = stdout_json(&run_cli(&get_after_unset));
    assert_eq!(fallback["value"], "native");
    assert_eq!(fallback["source_scope_type"], Value::Null);
}

#[test]
fn config_rejects_invalid_values_and_missing_scope_id() {
    let database = temp_database();
    let database_arg = database.to_string_lossy().into_owned();
    let base = ["--database", database_arg.as_str()];

    let mut invalid_enum = vec!["config", "set", SEED_EXECUTION_KEY, "docker"];
    invalid_enum.extend(base);
    invalid_enum.extend(["--scope", "user"]);
    let invalid = run_cli(&invalid_enum);
    assert!(!invalid.status.success(), "非法枚举值必须失败");
    let invalid_stderr = String::from_utf8_lossy(&invalid.stderr);
    assert!(
        invalid_stderr.contains("allowed_values"),
        "应说明枚举约束，实际：{invalid_stderr}"
    );

    let mut missing_scope_id = vec!["config", "set", SEED_EXECUTION_KEY, "native"];
    missing_scope_id.extend(base);
    missing_scope_id.extend(["--scope", "project"]);
    let missing = run_cli(&missing_scope_id);
    assert!(!missing.status.success(), "project 缺少 scope_id 必须失败");
    let missing_stderr = String::from_utf8_lossy(&missing.stderr);
    assert!(
        missing_stderr.contains("InvalidScope"),
        "应返回作用域错误，实际：{missing_stderr}"
    );
}
