//! 后台任务 SQLite 持久化测试：运行/终态写回、重启读取、中断恢复与截断输出。

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{setup_session, temp_root};
use oc_core::config_system::{
    ConfigFilter, ConfigScopeType, ConfigService, ConfigWrite, DefaultConfigValidator,
    EffectiveScope, KEY_TOOLS_BACKGROUND_AUTO_DELIVER,
};
use oc_core::harness::{
    BackgroundCompletion, BackgroundCompletionSink, BackgroundFuture, BackgroundSettings,
    BackgroundStatus, BackgroundTaskFinish, BackgroundTaskManager, BackgroundTaskSnapshot,
    DefaultBackgroundTaskManager, HarnessSettings, NativeExecutionEnvironment, SystemClock,
};
use oc_core::{CoreService, Repositories, RuntimeConfig};

const WAIT_ATTEMPTS: usize = 400;
const WAIT_INTERVAL: Duration = Duration::from_millis(10);

fn new_manager(
    repositories: &Repositories,
    settings: BackgroundSettings,
) -> Arc<dyn BackgroundTaskManager> {
    let settings = HarnessSettings {
        background: settings,
        ..HarnessSettings::default()
    };
    Arc::new(DefaultBackgroundTaskManager::new(
        Arc::clone(&repositories.background_tasks),
        Arc::new(settings),
        Arc::new(SystemClock),
        None,
    ))
}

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
fn big_output_command() -> (String, Vec<String>) {
    (
        "cmd".to_owned(),
        vec!["/C".to_owned(), format!("echo {}", "a".repeat(1500))],
    )
}

#[cfg(not(windows))]
fn big_output_command() -> (String, Vec<String>) {
    (
        "/bin/sh".to_owned(),
        vec!["-c".to_owned(), format!("printf '%s' {}", "a".repeat(1500))],
    )
}

fn start_request(
    session_id: &str,
    (program, args): (String, Vec<String>),
) -> oc_core::harness::BackgroundStartRequest {
    oc_core::harness::BackgroundStartRequest {
        session_id: session_id.to_owned(),
        program,
        args,
        cwd: std::env::current_dir().expect("当前目录"),
    }
}

struct RecordingSink {
    delivered: Arc<std::sync::Mutex<Vec<String>>>,
}

impl BackgroundCompletionSink for RecordingSink {
    fn on_completed(
        &self,
        completion: BackgroundCompletion,
    ) -> BackgroundFuture<'_, Result<(), oc_core::harness::BackgroundError>> {
        Box::pin(async move {
            self.delivered
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(completion.snapshot.id);
            Ok(())
        })
    }
}

#[tokio::test]
async fn pending_terminal_completions_are_redelivered_once_after_restart() {
    let root = temp_root("oc-background-redeliver");
    let (repositories, session_id) = setup_session(&root).await;
    let delivered = Arc::new(std::sync::Mutex::new(Vec::new()));
    let settings = HarnessSettings::default();
    let manager = DefaultBackgroundTaskManager::new(
        Arc::clone(&repositories.background_tasks),
        Arc::new(settings),
        Arc::new(SystemClock),
        Some(Arc::new(RecordingSink {
            delivered: Arc::clone(&delivered),
        })),
    );
    let snapshot = BackgroundTaskSnapshot {
        id: "replay-1".to_owned(),
        session_id: session_id.clone(),
        command: "echo done".to_owned(),
        status: BackgroundStatus::Succeeded,
        exit_code: Some(0),
        started_at_ms: 1,
        finished_at_ms: Some(2),
        total_bytes: 4,
        output_truncated: false,
    };
    repositories
        .background_tasks
        .insert_running(&snapshot)
        .await
        .expect("插入运行记录");
    repositories
        .background_tasks
        .finish(&BackgroundTaskFinish {
            id: snapshot.id.clone(),
            status: BackgroundStatus::Succeeded,
            exit_code: Some(0),
            finished_at_ms: 2,
            total_bytes: 4,
            output_truncated: false,
            output: Some(b"done".to_vec()),
        })
        .await
        .expect("写回终态");
    assert_eq!(manager.deliver_pending(10).await.expect("补投"), 1);
    assert_eq!(
        delivered
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_slice(),
        ["replay-1"]
    );
    assert_eq!(manager.deliver_pending(10).await.expect("幂等补投"), 0);
}

async fn wait_terminal_record(
    repositories: &Repositories,
    id: &str,
) -> oc_core::harness::BackgroundTaskRecord {
    for _ in 0..WAIT_ATTEMPTS {
        if let Some(record) = repositories
            .background_tasks
            .get(id)
            .await
            .expect("读取记录")
            && record.snapshot.status.is_terminal()
        {
            return record;
        }
        tokio::time::sleep(WAIT_INTERVAL).await;
    }
    panic!("等待后台任务终态持久化超时：{id}");
}

#[tokio::test]
async fn persists_lifecycle_and_survives_manager_restart() {
    let root = temp_root("oc-bg-persist");
    let (repositories, session_id) = setup_session(&root).await;
    let first = new_manager(&repositories, BackgroundSettings::default());
    let snapshot = first
        .start(
            Arc::new(NativeExecutionEnvironment),
            start_request(&session_id, echo_command("persist-ok")),
        )
        .await
        .expect("启动后台任务");
    let running = repositories
        .background_tasks
        .get(&snapshot.id)
        .await
        .expect("读取")
        .expect("running 记录");
    assert_eq!(running.snapshot.status, BackgroundStatus::Running);
    assert!(running.output.is_none());

    let terminal = wait_terminal_record(&repositories, &snapshot.id).await;
    assert_eq!(terminal.snapshot.status, BackgroundStatus::Succeeded);
    assert_eq!(terminal.snapshot.exit_code, Some(0));
    assert!(terminal.snapshot.finished_at_ms.is_some());
    assert!(terminal.snapshot.total_bytes > 0);
    let output = terminal.output.clone().expect("终态输出快照");
    assert!(String::from_utf8_lossy(&output).contains("persist-ok"));

    // 模拟重启：新管理器不持有内存运行态，只能从 SQLite 读取历史任务与输出。
    let restarted = new_manager(&repositories, BackgroundSettings::default());
    let listed = restarted.list(&session_id).await.expect("列出历史任务");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, snapshot.id);
    assert_eq!(listed[0].status, BackgroundStatus::Succeeded);
    let read = restarted
        .output(&snapshot.id, 0)
        .await
        .expect("读取输出")
        .expect("任务存在");
    assert!(read.content.contains("persist-ok"));
    assert!(!read.lost_prefix);
    let waited = restarted
        .wait_output(&snapshot.id, read.next_offset, 5_000)
        .await
        .expect("等待终态")
        .expect("任务存在");
    assert_eq!(waited.snapshot.status, BackgroundStatus::Succeeded);
    assert!(waited.content.is_empty());
    assert_eq!(waited.next_offset, read.next_offset);
}

#[tokio::test]
async fn recovers_legacy_running_tasks_as_interrupted() {
    let root = temp_root("oc-bg-recover");
    let (repositories, session_id) = setup_session(&root).await;
    let snapshot = new_running_snapshot("stale-task", &session_id);
    repositories
        .background_tasks
        .insert_running(&snapshot)
        .await
        .expect("插入遗留 running 记录");

    let recovered_manager = new_manager(&repositories, BackgroundSettings::default());
    let recovered = recovered_manager.recover_interrupted().await.expect("恢复");
    assert_eq!(recovered, 1);
    assert_eq!(
        recovered_manager
            .recover_interrupted()
            .await
            .expect("再次恢复"),
        0
    );

    let record = repositories
        .background_tasks
        .get("stale-task")
        .await
        .expect("读取")
        .expect("记录存在");
    assert_eq!(record.snapshot.status, BackgroundStatus::Interrupted);
    assert!(record.snapshot.finished_at_ms.is_some());
    assert!(record.snapshot.exit_code.is_none());
    assert!(record.output.is_none());

    let listed = recovered_manager.list(&session_id).await.expect("列出");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].status, BackgroundStatus::Interrupted);
    let output = recovered_manager
        .output("stale-task", 0)
        .await
        .expect("读取")
        .expect("任务存在");
    assert_eq!(output.snapshot.status, BackgroundStatus::Interrupted);
    assert!(output.content.is_empty());

    let second = new_running_snapshot("stale-task-2", &session_id);
    repositories
        .background_tasks
        .insert_running(&second)
        .await
        .expect("插入第二条");
    let service = CoreService::new(repositories.clone(), "token", "test").expect("创建服务");
    assert_eq!(
        service.recover_background_tasks().await.expect("服务恢复"),
        1
    );
    let record = repositories
        .background_tasks
        .get("stale-task-2")
        .await
        .expect("读取")
        .expect("记录存在");
    assert_eq!(record.snapshot.status, BackgroundStatus::Interrupted);
}

#[tokio::test]
async fn inserting_task_for_unknown_session_is_rejected_by_foreign_key() {
    let repositories = oc_core::SqliteDatabase::open_in_memory()
        .await
        .expect("内存库")
        .repositories();
    let snapshot = new_running_snapshot("orphan-task", "missing-session");
    let error = repositories
        .background_tasks
        .insert_running(&snapshot)
        .await
        .expect_err("未知会话必须被外键拒绝");
    assert!(error.to_string().contains("数据库错误"), "{error}");
    assert!(
        repositories
            .background_tasks
            .get("orphan-task")
            .await
            .expect("查询")
            .is_none()
    );
}

fn new_running_snapshot(id: &str, session_id: &str) -> BackgroundTaskSnapshot {
    BackgroundTaskSnapshot {
        id: id.to_owned(),
        session_id: session_id.to_owned(),
        command: "sleep 100".to_owned(),
        status: BackgroundStatus::Running,
        exit_code: None,
        started_at_ms: 100,
        finished_at_ms: None,
        total_bytes: 0,
        output_truncated: false,
    }
}

#[tokio::test]
async fn persists_truncated_tail_and_preserves_offset_semantics() {
    let root = temp_root("oc-bg-truncate");
    let (repositories, session_id) = setup_session(&root).await;
    let settings = BackgroundSettings {
        max_output_bytes: 1_024,
        ..BackgroundSettings::default()
    };
    let first = new_manager(&repositories, settings);
    let snapshot = first
        .start(
            Arc::new(NativeExecutionEnvironment),
            start_request(&session_id, big_output_command()),
        )
        .await
        .expect("启动大输出任务");
    let terminal = wait_terminal_record(&repositories, &snapshot.id).await;
    assert_eq!(terminal.snapshot.status, BackgroundStatus::Succeeded);
    assert!(terminal.snapshot.output_truncated);
    assert!(terminal.snapshot.total_bytes >= 1_500);
    let output = terminal.output.expect("尾部输出");
    assert!(output.len() <= 1_024, "持久化尾部不得超过输出上限");
    assert!(!output.is_empty());

    let restarted = new_manager(&repositories, BackgroundSettings::default());
    let read = restarted
        .output(&snapshot.id, 0)
        .await
        .expect("读取")
        .expect("任务存在");
    assert!(read.lost_prefix, "旧偏移应报告前缀丢失");
    assert!(read.next_offset <= terminal.snapshot.total_bytes);
    // Windows `cmd /C echo` 会在输出尾部追加 CRLF，校验主体为尾部连续的 a 字节。
    let payload = read.content.trim_end_matches(['\r', '\n']);
    assert!(!payload.is_empty());
    assert!(payload.bytes().all(|byte| byte == b'a'));
    let tail = restarted
        .output(&snapshot.id, read.next_offset)
        .await
        .expect("读取")
        .expect("任务存在");
    assert!(tail.content.is_empty());
}

#[tokio::test]
async fn runtime_config_resolves_background_auto_deliver() {
    let repositories = oc_core::SqliteDatabase::open_in_memory()
        .await
        .expect("内存库")
        .repositories();
    let config = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    );
    let definitions = config
        .list_definitions(ConfigFilter::default())
        .await
        .expect("列出定义");
    assert!(
        definitions
            .iter()
            .any(|definition| definition.config_key == KEY_TOOLS_BACKGROUND_AUTO_DELIVER)
    );
    let defaults = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("默认后台配置");
    assert!(defaults.settings.background.auto_deliver);
    config
        .set(ConfigWrite {
            config_key: KEY_TOOLS_BACKGROUND_AUTO_DELIVER.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: serde_json::json!(false),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect("写入后台自动回灌覆盖");
    let overridden = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("覆盖后后台配置");
    assert!(!overridden.settings.background.auto_deliver);
}
