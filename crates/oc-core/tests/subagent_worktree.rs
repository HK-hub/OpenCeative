//! 子代理 worktree 隔离测试：隔离执行、自动清理/保留、开关 fail closed、续聊复用与重建。

mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use common::harness_support::{final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::Repositories;
use oc_core::harness::tools::{SubagentTool, Tool};
use oc_core::harness::worktree::{
    CleanupWorktreesOutcome, CleanupWorktreesRequest, CreateWorktreePrRequest,
    CreateWorktreeRequest, KeepWorktreeRequest, MergeWorktreeOutcome, MergeWorktreeRequest,
    RemoveWorktreeRequest, WorktreeError, WorktreePrOutcome,
};
use oc_core::harness::{
    AgentLoopFactory, AgentLoopFactoryDeps, ApprovalGateway, AutoApprovalGateway, BuiltinToolDeps,
    ChatProvider, ChatResponse, Clock, DefaultSessionRunner, DefaultSubagentManager,
    HarnessSettings, HookRegistry, InMemoryTelemetry, InMemoryToolRegistry, LoopRuntime,
    MockProvider, NativeExecutionEnvironment, ParentAwareSubagentModelResolver, PolicyEvaluator,
    RulePolicyEvaluator, SUBAGENT_ISOLATION_WORKTREE, SessionRunner, SessionRunnerDeps,
    SettingsProvider, SubagentError, SubagentIsolation, SubagentLaunch, SubagentManager,
    SubagentOutcome, SubagentRegistry, SubagentRequest, SubagentResumeRequest, SubagentRuntime,
    SystemClock, TelemetrySink, ToolContext, ToolRegistry, TurnRegistry, WorktreeFuture,
    WorktreeManager, WorktreeRecord, WorktreeSettings, WorktreeStatus, default_code_rules,
};
use oc_protocol::{ApprovalDecision, tools};
use serde_json::json;

const DIRTY_MARKER: &str = "dirty.flag";
const CLEAN_MARKER: &str = "cwd_marker.txt";

#[derive(Clone)]
struct FakeWorktree {
    repo_root: PathBuf,
    records: Arc<Mutex<Vec<WorktreeRecord>>>,
    create_calls: Arc<AtomicUsize>,
}

impl FakeWorktree {
    fn new(repo_root: PathBuf) -> Self {
        Self {
            repo_root,
            records: Arc::new(Mutex::new(Vec::new())),
            create_calls: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn create_calls(&self) -> usize {
        self.create_calls.load(Ordering::SeqCst)
    }

    fn status_of(&self, name: &str) -> Option<WorktreeStatus> {
        self.records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|record| record.name == name)
            .map(|record| record.status)
    }
}

impl WorktreeManager for FakeWorktree {
    fn create(
        &self,
        request: CreateWorktreeRequest,
    ) -> WorktreeFuture<'_, Result<WorktreeRecord, WorktreeError>> {
        let repo_root = self.repo_root.clone();
        let records = Arc::clone(&self.records);
        let create_calls = Arc::clone(&self.create_calls);
        Box::pin(async move {
            create_calls.fetch_add(1, Ordering::SeqCst);
            let path = repo_root
                .join(".opencreative")
                .join("worktrees")
                .join(&request.name);
            std::fs::create_dir_all(&path)
                .map_err(|error| WorktreeError::Git(error.to_string()))?;
            std::fs::write(path.join("tracked.txt"), "base\n")
                .map_err(|error| WorktreeError::Git(error.to_string()))?;
            let record = WorktreeRecord {
                id: format!("wt-{}", request.name),
                name: request.name.clone(),
                board_session_id: request.board_session_id.clone(),
                repo_root: repo_root.to_string_lossy().into_owned(),
                path: path.to_string_lossy().into_owned(),
                branch: format!("oc-wt/{}", request.name),
                base_branch: "HEAD".to_owned(),
                base_commit: "base-sha".to_owned(),
                task_id: request.task_id,
                status: WorktreeStatus::Active,
                created_at_ms: 1,
                updated_at_ms: 1,
            };
            records
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(record.clone());
            Ok(record)
        })
    }

    fn remove(
        &self,
        request: RemoveWorktreeRequest,
    ) -> WorktreeFuture<'_, Result<WorktreeRecord, WorktreeError>> {
        let records = Arc::clone(&self.records);
        Box::pin(async move {
            let mut guard = records.lock().unwrap_or_else(PoisonError::into_inner);
            let record = guard
                .iter_mut()
                .find(|record| record.name == request.name)
                .ok_or_else(|| WorktreeError::NotFound(request.name.clone()))?;
            if record.status == WorktreeStatus::Removed {
                return Err(WorktreeError::AlreadyRemoved(request.name));
            }
            let dirty = Path::new(&record.path).join(DIRTY_MARKER).exists();
            if dirty && !request.discard_changes {
                return Err(WorktreeError::Dirty {
                    name: record.name.clone(),
                    files: 1,
                    commits: 0,
                });
            }
            let _ = std::fs::remove_dir_all(&record.path);
            record.status = WorktreeStatus::Removed;
            Ok(record.clone())
        })
    }

    fn keep(
        &self,
        request: KeepWorktreeRequest,
    ) -> WorktreeFuture<'_, Result<WorktreeRecord, WorktreeError>> {
        let records = Arc::clone(&self.records);
        Box::pin(async move {
            let mut guard = records.lock().unwrap_or_else(PoisonError::into_inner);
            let record = guard
                .iter_mut()
                .find(|record| record.name == request.name)
                .ok_or_else(|| WorktreeError::NotFound(request.name.clone()))?;
            record.status = WorktreeStatus::Kept;
            Ok(record.clone())
        })
    }

    fn list(&self, _cwd: &Path) -> WorktreeFuture<'_, Result<Vec<WorktreeRecord>, WorktreeError>> {
        let snapshot = self
            .records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        Box::pin(async move { Ok(snapshot) })
    }

    fn merge(
        &self,
        _request: MergeWorktreeRequest,
    ) -> WorktreeFuture<'_, Result<MergeWorktreeOutcome, WorktreeError>> {
        Box::pin(async { Err(WorktreeError::Git("FakeWorktree 不支持 merge".to_owned())) })
    }

    fn create_pr(
        &self,
        _request: CreateWorktreePrRequest,
    ) -> WorktreeFuture<'_, Result<WorktreePrOutcome, WorktreeError>> {
        Box::pin(async {
            Err(WorktreeError::Git(
                "FakeWorktree 不支持 create_pr".to_owned(),
            ))
        })
    }

    fn cleanup(
        &self,
        _request: CleanupWorktreesRequest,
    ) -> WorktreeFuture<'_, Result<CleanupWorktreesOutcome, WorktreeError>> {
        Box::pin(async { Err(WorktreeError::Git("FakeWorktree 不支持 cleanup".to_owned())) })
    }
}

struct SubagentCase {
    root: PathBuf,
    repositories: Repositories,
    session_id: String,
    manager: Arc<dyn SubagentManager>,
    worktree: FakeWorktree,
}

async fn case(
    prefix: &str,
    settings: HarnessSettings,
    responses: Vec<ChatResponse>,
) -> SubagentCase {
    let root = temp_root(prefix);
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(responses));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let settings = Arc::new(settings);
    let settings_provider: Arc<dyn SettingsProvider> = settings.clone();
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let turns = Arc::new(TurnRegistry::with_recovery(&repositories, clock));
    let loop_runtime = Arc::new(LoopRuntime::for_repositories(&provider_dyn, &repositories));
    let policy: Arc<dyn PolicyEvaluator> = Arc::new(RulePolicyEvaluator::new(default_code_rules()));
    let approvals: Arc<dyn ApprovalGateway> =
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow));
    let registry = InMemoryToolRegistry::builtin_code_with_deps(BuiltinToolDeps::default());
    let base_tools: Arc<dyn ToolRegistry> = Arc::new(registry);
    let loop_factory = Arc::new(AgentLoopFactory::new(AgentLoopFactoryDeps {
        runtime: Arc::clone(&loop_runtime),
        repositories: repositories.clone(),
        provider: Arc::clone(&provider_dyn),
        policy,
        approvals: Arc::clone(&approvals),
        settings: Arc::clone(&settings_provider),
        hooks: Arc::new(HookRegistry::empty()),
        tools: Arc::clone(&base_tools),
    }));
    let telemetry: Arc<dyn TelemetrySink> = Arc::new(InMemoryTelemetry::new());
    let session_runner: Arc<dyn SessionRunner> =
        Arc::new(DefaultSessionRunner::new(SessionRunnerDeps {
            factory: Arc::clone(&loop_factory),
            turns,
            repositories: repositories.clone(),
            scope_resolver: Arc::clone(&loop_runtime.scope_resolver),
            telemetry,
            clock: Arc::clone(&loop_runtime.clock),
        }));
    let worktree = FakeWorktree::new(root.join("repo"));
    let runtime = SubagentRuntime {
        repositories: repositories.clone(),
        tools: base_tools,
        approvals,
        loop_factory: Arc::clone(&loop_factory),
        session_runner,
        worktrees: Some(Arc::new(worktree.clone())),
    };
    let manager: Arc<dyn SubagentManager> = Arc::new(DefaultSubagentManager::new(
        runtime,
        Arc::clone(&settings_provider),
        Arc::new(SubagentRegistry::builtin()),
        Arc::new(ParentAwareSubagentModelResolver::new(
            Arc::clone(&loop_runtime.scope_resolver),
            settings_provider,
        )),
    ));
    SubagentCase {
        root,
        repositories,
        session_id,
        manager,
        worktree,
    }
}

async fn spawn_foreground(
    case: &SubagentCase,
    isolation: SubagentIsolation,
    prompt: &str,
) -> Result<SubagentOutcome, SubagentError> {
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let request = SubagentRequest {
        parent_session_id: case.session_id.clone(),
        description: "隔离任务".to_owned(),
        prompt: prompt.to_owned(),
        subagent_type: "general-purpose".to_owned(),
        run_in_background: false,
        fork_context: false,
        isolation,
        model: None,
        parent_policy: None,
    };
    match case.manager.spawn(request, cancel).await? {
        SubagentLaunch::Completed(outcome) => Ok(outcome),
        SubagentLaunch::Started(_) => panic!("前台委派不应返回后台快照"),
    }
}

async fn resume_foreground(
    case: &SubagentCase,
    session_id: &str,
) -> Result<SubagentOutcome, SubagentError> {
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let request = SubagentResumeRequest {
        parent_session_id: case.session_id.clone(),
        session_id: session_id.to_owned(),
        prompt: "继续隔离任务".to_owned(),
        description: None,
        run_in_background: false,
        model: None,
        parent_policy: None,
    };
    match case.manager.resume(request, cancel).await? {
        SubagentLaunch::Completed(outcome) => Ok(outcome),
        SubagentLaunch::Started(_) => panic!("前台续聊不应返回后台快照"),
    }
}

#[tokio::test]
async fn isolated_child_runs_in_worktree_and_auto_cleans_without_changes() {
    let case = case(
        "oc-subagent-wt-clean",
        HarnessSettings::default(),
        vec![
            tool_response(
                "call-write",
                tools::WRITE_FILE,
                r#"{"path":"cwd_marker.txt","content":"inside"}"#,
            ),
            final_response("子代理完成"),
        ],
    )
    .await;
    let outcome = spawn_foreground(&case, SubagentIsolation::Worktree, "写一个标记文件")
        .await
        .expect("隔离子代理应完成");
    let worktree = outcome.worktree.expect("隔离运行应有 worktree 结果");
    assert!(!worktree.retained, "无改动应自动清理 worktree");
    assert_eq!(
        case.worktree.status_of(&worktree.name),
        Some(WorktreeStatus::Removed)
    );
    assert!(!Path::new(&worktree.path).exists(), "worktree 目录应被删除");
    assert!(
        !case.root.join("project").join(CLEAN_MARKER).exists(),
        "子代理写入不得污染主工作区"
    );
    assert_eq!(case.worktree.create_calls(), 1);
}

#[tokio::test]
async fn isolated_child_changes_keep_worktree_and_report_path() {
    let case = case(
        "oc-subagent-wt-dirty",
        HarnessSettings::default(),
        vec![
            tool_response(
                "call-dirty",
                tools::WRITE_FILE,
                r#"{"path":"dirty.flag","content":"changed"}"#,
            ),
            final_response("子代理有改动"),
        ],
    )
    .await;
    let outcome = spawn_foreground(&case, SubagentIsolation::Worktree, "修改文件")
        .await
        .expect("隔离子代理应完成");
    let worktree = outcome.worktree.expect("隔离运行应有 worktree 结果");
    assert!(worktree.retained, "有改动必须保留 worktree");
    assert_eq!(worktree.dirty_files, 1);
    assert_eq!(
        case.worktree.status_of(&worktree.name),
        Some(WorktreeStatus::Kept)
    );
    assert!(Path::new(&worktree.path).join(DIRTY_MARKER).exists());
    assert!(
        !case.root.join("project").join(DIRTY_MARKER).exists(),
        "改动必须留在 worktree 而非主工作区"
    );
}

#[tokio::test]
async fn worktree_isolation_fails_closed_when_disabled() {
    let settings = HarnessSettings {
        worktree: WorktreeSettings {
            enabled: false,
            ..WorktreeSettings::default()
        },
        ..HarnessSettings::default()
    };
    let case = case("oc-subagent-wt-disabled", settings, vec![]).await;
    let error = spawn_foreground(&case, SubagentIsolation::Worktree, "不应执行")
        .await
        .expect_err("worktree 关闭时隔离请求必须拒绝");
    assert!(
        matches!(error, SubagentError::IsolationUnavailable(_)),
        "{error}"
    );
    assert_eq!(case.worktree.create_calls(), 0, "关闭时不得创建 worktree");
    let sessions = case
        .repositories
        .sessions
        .list_sessions()
        .await
        .expect("会话列表");
    assert_eq!(sessions.len(), 1, "关闭时不得创建子会话");
}

#[tokio::test]
async fn resume_reuses_kept_worktree_and_recreates_cleaned_worktree() {
    let case = case(
        "oc-subagent-wt-resume",
        HarnessSettings::default(),
        vec![
            tool_response(
                "call-dirty",
                tools::WRITE_FILE,
                r#"{"path":"dirty.flag","content":"changed"}"#,
            ),
            final_response("保留改动"),
            final_response("续聊完成"),
            final_response("无改动完成"),
            final_response("清理后再次续聊"),
        ],
    )
    .await;
    let first = spawn_foreground(&case, SubagentIsolation::Worktree, "制造改动")
        .await
        .expect("首次隔离执行");
    let first_worktree = first.worktree.clone().expect("worktree");
    assert!(first_worktree.retained);
    let resumed = resume_foreground(&case, &first.session_id)
        .await
        .expect("续聊");
    let resumed_worktree = resumed.worktree.expect("续聊 worktree");
    assert_eq!(
        resumed_worktree.name, first_worktree.name,
        "应复用仍可用的 worktree"
    );
    assert_eq!(case.worktree.create_calls(), 1, "复用不应新建 worktree");

    let clean = spawn_foreground(&case, SubagentIsolation::Worktree, "无改动")
        .await
        .expect("无改动隔离执行");
    let clean_worktree = clean.worktree.expect("worktree");
    assert!(!clean_worktree.retained);
    let recreated = resume_foreground(&case, &clean.session_id)
        .await
        .expect("重建后续聊");
    let recreated_worktree = recreated.worktree.expect("重建 worktree");
    assert_ne!(
        recreated_worktree.name, clean_worktree.name,
        "已清理应新建 worktree"
    );
    assert_eq!(case.worktree.create_calls(), 3);
}

#[tokio::test]
async fn subagent_tool_exposes_isolation_and_rejects_unknown_value() {
    let case = case("oc-subagent-wt-schema", HarnessSettings::default(), vec![]).await;
    let tool = SubagentTool::new(Arc::clone(&case.manager));
    let schema = tool.parameters_schema();
    assert_eq!(
        schema["properties"]["isolation"]["enum"],
        json!(["none", SUBAGENT_ISOLATION_WORKTREE])
    );
    let cwd = case
        .repositories
        .sessions
        .get_session(&case.session_id)
        .await
        .expect("读取会话")
        .expect("会话存在")
        .cwd;
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let context = ToolContext::new(
        &cwd,
        Arc::new(HarnessSettings::default()),
        cancel,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("工具上下文")
    .with_session_id(case.session_id.clone());
    let error = tool
        .execute(
            &context,
            json!({"description":"x","prompt":"y","isolation":"remote"}),
        )
        .await
        .expect_err("未知隔离模式应拒绝");
    assert!(error.to_string().contains("isolation"), "{error}");
}
