//! 后台任务集成测试：真实子进程生命周期、增量输出、有限等待、并发上限与工具/装配接线。

mod common;

use std::path::Path;
use std::sync::Arc;

use common::{setup_session, temp_root};
use oc_core::Repositories;
use oc_core::harness::{
    AutoApprovalGateway, BackgroundError, BackgroundOutput, BackgroundSettings,
    BackgroundStartRequest, BackgroundStatus, BackgroundTaskManager, BackgroundTaskSnapshot,
    BuiltinToolDeps, DefaultBackgroundTaskManager, Harness, HarnessSettings, InMemoryToolRegistry,
    MockProvider, NativeExecutionEnvironment, PolicyAction, PolicyEvaluator, PolicyInput,
    PolicyScope, RulePolicyEvaluator, SystemClock, ToolContext, ToolRegistry, default_code_rules,
};
use oc_protocol::{ApprovalDecision, ApprovalRisk, tools};
use serde_json::json;

const ID_PREFIX: &str = "id=";
const NEXT_OFFSET_PREFIX: &str = "next_offset=";
const STATUS_SUCCEEDED: &str = "status=succeeded";
const STATUS_KILLED: &str = "status=killed";
const WAIT_LIMIT_MS: u64 = 5_000;
const MAX_WAIT_ROUNDS: usize = 40;

#[cfg(windows)]
fn echo_command(marker: &str) -> (String, Vec<String>) {
    (
        "cmd".to_owned(),
        vec!["/C".to_owned(), format!("echo {marker}")],
    )
}

#[cfg(not(windows))]
fn echo_command(marker: &str) -> (String, Vec<String>) {
    (
        "/bin/sh".to_owned(),
        vec!["-c".to_owned(), format!("echo {marker}")],
    )
}

#[cfg(windows)]
fn long_running_command() -> (String, Vec<String>) {
    (
        "cmd".to_owned(),
        vec!["/C".to_owned(), "ping -n 10 127.0.0.1".to_owned()],
    )
}

#[cfg(not(windows))]
fn long_running_command() -> (String, Vec<String>) {
    (
        "/bin/sh".to_owned(),
        vec!["-c".to_owned(), "sleep 30".to_owned()],
    )
}

fn manager_with(
    repositories: &Repositories,
    max_concurrent: usize,
) -> Arc<dyn BackgroundTaskManager> {
    let settings = HarnessSettings {
        background: BackgroundSettings {
            max_concurrent,
            ..BackgroundSettings::default()
        },
        ..HarnessSettings::default()
    };
    Arc::new(DefaultBackgroundTaskManager::new(
        Arc::clone(&repositories.background_tasks),
        Arc::new(settings),
        Arc::new(SystemClock),
        None,
    ))
}

fn start_request(
    session_id: &str,
    (program, args): (String, Vec<String>),
) -> BackgroundStartRequest {
    BackgroundStartRequest {
        session_id: session_id.to_owned(),
        program,
        args,
        cwd: std::env::current_dir().expect("当前目录"),
    }
}

async fn start_native(
    manager: &Arc<dyn BackgroundTaskManager>,
    session_id: &str,
    command: (String, Vec<String>),
) -> BackgroundTaskSnapshot {
    manager
        .start(
            Arc::new(NativeExecutionEnvironment),
            start_request(session_id, command),
        )
        .await
        .expect("启动后台任务")
}

async fn collect_until_terminal(
    manager: &Arc<dyn BackgroundTaskManager>,
    id: &str,
) -> (BackgroundOutput, String) {
    let mut offset = 0_u64;
    let mut collected = String::new();
    for _ in 0..MAX_WAIT_ROUNDS {
        let output = manager
            .wait_output(id, offset, WAIT_LIMIT_MS)
            .await
            .expect("等待不报错")
            .expect("任务存在");
        offset = output.next_offset;
        collected.push_str(&output.content);
        if output.snapshot.status.is_terminal() {
            return (output, collected);
        }
    }
    panic!("后台任务未在限定轮次内进入终态：{id}");
}

async fn context_for(root: &Path, session_id: &str) -> ToolContext {
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    ToolContext::new(
        root.join("project"),
        Arc::new(HarnessSettings::default()),
        cancel_rx,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("构造工具上下文")
    .with_session_id(session_id)
}

fn parse_id(content: &str) -> String {
    content
        .split(ID_PREFIX)
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .expect("启动结果应包含 id")
        .to_owned()
}

fn parse_next_offset(content: &str) -> u64 {
    content
        .split_whitespace()
        .find_map(|part| part.strip_prefix(NEXT_OFFSET_PREFIX))
        .and_then(|value| value.parse::<u64>().ok())
        .expect("输出头应包含 next_offset")
}

#[tokio::test]
async fn runs_command_and_reads_output_until_completion() {
    let root = temp_root("oc-background-run");
    let (repositories, session_id) = setup_session(&root).await;
    let manager = manager_with(&repositories, 4);
    let snapshot = start_native(&manager, &session_id, echo_command("bg-ok")).await;
    assert_eq!(snapshot.status, BackgroundStatus::Running);
    assert!(snapshot.finished_at_ms.is_none());

    let (final_output, collected) = collect_until_terminal(&manager, &snapshot.id).await;
    assert_eq!(final_output.snapshot.status, BackgroundStatus::Succeeded);
    assert_eq!(final_output.snapshot.exit_code, Some(0));
    assert!(final_output.snapshot.finished_at_ms.is_some());
    assert!(collected.contains("bg-ok"), "输出应包含标记：{collected}");
    assert!(final_output.snapshot.total_bytes > 0);

    let listed = manager.list(&session_id).await.expect("列出后台任务");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, snapshot.id);
    assert!(
        manager
            .list("session-b")
            .await
            .expect("空会话列表")
            .is_empty()
    );

    let tail = manager
        .wait_output(&snapshot.id, final_output.next_offset, 0)
        .await
        .expect("等待不报错")
        .expect("任务存在");
    assert!(tail.content.is_empty());
    assert_eq!(tail.next_offset, final_output.next_offset);

    assert!(manager.output("missing", 0).await.expect("查询").is_none());
    assert!(
        manager
            .wait_output("missing", 0, 0)
            .await
            .expect("等待")
            .is_none()
    );
}

#[tokio::test]
async fn kill_terminates_running_task_tree() {
    let root = temp_root("oc-background-kill");
    let (repositories, session_id) = setup_session(&root).await;
    let manager = manager_with(&repositories, 4);
    let snapshot = start_native(&manager, &session_id, long_running_command()).await;
    assert_eq!(snapshot.status, BackgroundStatus::Running);
    assert!(manager.kill(&snapshot.id), "首次 kill 应返回 true");
    assert!(!manager.kill(&snapshot.id), "重复 kill 应返回 false");

    let (final_output, _) = collect_until_terminal(&manager, &snapshot.id).await;
    assert_eq!(final_output.snapshot.status, BackgroundStatus::Killed);
    assert!(
        manager.list(&session_id).await.expect("列表")[0]
            .status
            .is_terminal()
    );
    assert!(!manager.kill("missing"));
}

#[tokio::test]
async fn concurrency_limit_rejects_extra_task_until_slot_frees() {
    let root = temp_root("oc-background-limit");
    let (repositories, session_id) = setup_session(&root).await;
    let manager = manager_with(&repositories, 1);
    let first = start_native(&manager, &session_id, long_running_command()).await;
    let error = manager
        .start(
            Arc::new(NativeExecutionEnvironment),
            start_request(&session_id, echo_command("second")),
        )
        .await
        .expect_err("超过并发上限必须拒绝");
    assert!(matches!(error, BackgroundError::ConcurrencyLimit(1)));
    assert!(manager.kill(&first.id));
    let (killed, _) = collect_until_terminal(&manager, &first.id).await;
    assert_eq!(killed.snapshot.status, BackgroundStatus::Killed);

    let second = start_native(&manager, &session_id, echo_command("second")).await;
    let (done, collected) = collect_until_terminal(&manager, &second.id).await;
    assert_eq!(done.snapshot.status, BackgroundStatus::Succeeded);
    assert!(collected.contains("second"));
}

#[tokio::test]
async fn invalid_start_requests_are_rejected() {
    let repositories = oc_core::SqliteDatabase::open_in_memory()
        .await
        .expect("内存库")
        .repositories();
    let manager = manager_with(&repositories, 2);
    let empty = manager
        .start(
            Arc::new(NativeExecutionEnvironment),
            BackgroundStartRequest {
                session_id: "s".to_owned(),
                program: "   ".to_owned(),
                args: Vec::new(),
                cwd: std::env::current_dir().expect("当前目录"),
            },
        )
        .await
        .expect_err("空 program 必须拒绝");
    assert_eq!(empty, BackgroundError::EmptyProgram);

    let missing_cwd = manager
        .start(
            Arc::new(NativeExecutionEnvironment),
            BackgroundStartRequest {
                session_id: "s".to_owned(),
                program: "cmd".to_owned(),
                args: Vec::new(),
                cwd: std::path::PathBuf::from("Z:\\missing-opencreative-dir"),
            },
        )
        .await
        .expect_err("不存在的工作目录必须拒绝");
    assert!(matches!(missing_cwd, BackgroundError::Spawn(_)));
}

#[tokio::test]
async fn background_tools_start_list_read_wait_and_kill() {
    let root = temp_root("oc-background-tools");
    let (repositories, session_id) = setup_session(&root).await;
    let manager = manager_with(&repositories, 4);
    let registry = InMemoryToolRegistry::builtin_code_with_deps(BuiltinToolDeps {
        background: Some(Arc::clone(&manager)),
        tasks: Some(Arc::clone(&repositories.tasks)),
        ..BuiltinToolDeps::default()
    });
    let context = context_for(&root, &session_id).await;

    let start = registry
        .get(tools::BACKGROUND_START)
        .expect("注册 background_start");
    let (program, args) = echo_command("tool-ok");
    let started = start
        .execute(&context, json!({"program": program, "args": args}))
        .await
        .expect("执行 background_start");
    assert!(!started.is_error, "启动失败：{}", started.content);
    let id = parse_id(&started.content);

    let list = registry
        .get(tools::BACKGROUND_LIST)
        .expect("注册 background_list");
    let listed = list
        .execute(&context, json!({}))
        .await
        .expect("执行 background_list");
    assert!(
        listed.content.contains(&id),
        "列表应包含新任务：{}",
        listed.content
    );

    let output_tool = registry
        .get(tools::BACKGROUND_OUTPUT)
        .expect("注册 background_output");
    let mut offset = 0_u64;
    let mut responses = String::new();
    let mut succeeded = false;
    for _ in 0..MAX_WAIT_ROUNDS {
        let result = output_tool
            .execute(
                &context,
                json!({"id": id, "offset": offset, "wait_ms": WAIT_LIMIT_MS}),
            )
            .await
            .expect("执行 background_output");
        assert!(!result.is_error, "读取失败：{}", result.content);
        offset = parse_next_offset(&result.content);
        responses.push_str(&result.content);
        if result.content.contains(STATUS_SUCCEEDED) {
            succeeded = true;
            break;
        }
    }
    assert!(succeeded, "任务应在限定轮次内成功结束：{responses}");
    assert!(responses.contains("tool-ok"), "输出应包含标记：{responses}");

    let kill = registry
        .get(tools::BACKGROUND_KILL)
        .expect("注册 background_kill");
    let finished_kill = kill
        .execute(&context, json!({"id": id}))
        .await
        .expect("执行 background_kill");
    assert!(finished_kill.is_error, "已结束任务 kill 应提示不可终止");

    let (program, args) = long_running_command();
    let started_long = start
        .execute(&context, json!({"program": program, "args": args}))
        .await
        .expect("启动长任务");
    assert!(!started_long.is_error, "启动失败：{}", started_long.content);
    let long_id = parse_id(&started_long.content);
    let killed = kill
        .execute(&context, json!({"id": long_id}))
        .await
        .expect("终止长任务");
    assert!(!killed.is_error, "终止失败：{}", killed.content);
    let mut offset = 0_u64;
    let mut killed_seen = false;
    for _ in 0..MAX_WAIT_ROUNDS {
        let waited = output_tool
            .execute(
                &context,
                json!({"id": long_id, "offset": offset, "wait_ms": WAIT_LIMIT_MS}),
            )
            .await
            .expect("等待长任务结束");
        assert!(!waited.is_error, "读取失败：{}", waited.content);
        offset = parse_next_offset(&waited.content);
        if waited.content.contains(STATUS_KILLED) {
            killed_seen = true;
            break;
        }
    }
    assert!(killed_seen, "长任务应进入 killed 终态");
}

#[tokio::test]
async fn background_tools_validate_arguments() {
    let root = temp_root("oc-background-args");
    let (repositories, session_id) = setup_session(&root).await;
    let registry = InMemoryToolRegistry::builtin_code_with_deps(BuiltinToolDeps {
        background: Some(manager_with(&repositories, 2)),
        tasks: Some(Arc::clone(&repositories.tasks)),
        ..BuiltinToolDeps::default()
    });
    let context = context_for(&root, &session_id).await;
    let output_tool = registry
        .get(tools::BACKGROUND_OUTPUT)
        .expect("注册 background_output");
    let too_long = output_tool
        .execute(&context, json!({"id": "x", "wait_ms": 999_999_999_u64}))
        .await
        .expect_err("超过配置上限必须拒绝");
    assert!(
        too_long.to_string().contains("wait_ms"),
        "错误应指向 wait_ms：{too_long}"
    );
    let missing = output_tool
        .execute(&context, json!({"id": "missing"}))
        .await
        .expect("查询不存在任务");
    assert!(missing.is_error);

    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let no_session = ToolContext::new(
        root.join("project"),
        Arc::new(HarnessSettings::default()),
        cancel_rx,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("构造无会话上下文");
    let start = registry
        .get(tools::BACKGROUND_START)
        .expect("注册 background_start");
    let error = start
        .execute(&no_session, json!({"program": "cmd"}))
        .await
        .expect_err("缺少会话必须拒绝");
    assert!(
        error.to_string().contains("会话"),
        "错误应说明缺少会话：{error}"
    );
}

#[tokio::test]
async fn harness_assembly_registers_background_tools_and_policy_rules() {
    let repositories = oc_core::SqliteDatabase::open_in_memory()
        .await
        .expect("打开内存库")
        .repositories();
    let provider: Arc<dyn oc_core::harness::ChatProvider> = Arc::new(MockProvider::new(vec![]));
    let harness = Harness::new(
        &repositories,
        provider,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let names = harness.tools.names();
    for expected in [
        tools::BACKGROUND_START,
        tools::BACKGROUND_LIST,
        tools::BACKGROUND_OUTPUT,
        tools::BACKGROUND_KILL,
    ] {
        assert!(
            names.iter().any(|name| name == expected),
            "缺少工具 {expected}"
        );
    }

    let engine = RulePolicyEvaluator::new(default_code_rules());
    let action_for = |name: &str, risk: ApprovalRisk| {
        engine
            .evaluate(&PolicyInput::new(
                name,
                risk,
                json!({}),
                ".",
                PolicyScope::default(),
            ))
            .action
    };
    assert_eq!(
        action_for(tools::BACKGROUND_START, ApprovalRisk::Medium),
        PolicyAction::Ask,
        "启动后台任务默认需要审批"
    );
    for name in [
        tools::BACKGROUND_LIST,
        tools::BACKGROUND_OUTPUT,
        tools::BACKGROUND_KILL,
    ] {
        assert_eq!(
            action_for(name, ApprovalRisk::Low),
            PolicyAction::Allow,
            "{name} 默认放行"
        );
    }
}
