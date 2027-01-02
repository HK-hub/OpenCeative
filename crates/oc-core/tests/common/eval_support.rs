//! 评测测试共享夹具：脚本化模型响应、工作区写入、AgentLoop 装配与 cassette 录制。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use oc_core::harness::{
    AgentLoopDeps, AutoApprovalGateway, CassetteId, CassetteProvider, CassetteStore, ChatProvider,
    ChatResponse, EvalRunnerOptions, EvalScenario, EvalStoreFactory, HarnessError, HarnessSettings,
    HookRegistry, InMemoryToolRegistry, MockProvider, PathSubstitutionCanonicalizer,
    ProviderToolCall, RulePolicyEvaluator, StateMachineAgentLoop, TokenUsage, default_code_rules,
};
use oc_core::{InMemoryEvalStoreFactory, Repositories};
use oc_protocol::{ApprovalDecision, CreateSessionParams, TurnResultStatus, TurnStartResult};

/// 代码修复场景标识（对应 `evals/scenarios/code_fix`）。
pub const SCENARIO_CODE_FIX: &str = "code_fix";
/// 只读问答场景标识。
pub const SCENARIO_READONLY_QA: &str = "readonly_qa";
/// 审批写入场景标识。
pub const SCENARIO_APPROVAL_WRITE: &str = "approval_write";
/// 长会话压缩场景标识。
pub const SCENARIO_LONG_COMPACTION: &str = "long_compaction";

/// 录制时写入响应的固定 token 用量，保证报告字段非零且可复现。
const RECORDED_INPUT_TOKENS: u64 = 12;
const RECORDED_OUTPUT_TOKENS: u64 = 4;
/// 录制场景临时工作区前缀。
const RECORD_WORKSPACE_PREFIX: &str = "oc-eval-record";
/// 录制内存库中注册的项目名。
const EVAL_PROJECT_NAME: &str = "eval";

/// 返回仓库根目录（`crates/oc-core` 的上两级）。
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("oc-core 应位于 crates/ 目录下")
        .to_path_buf()
}

/// 创建带随机后缀的临时评测工作区目录。
pub fn temp_workspace(prefix: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&path).expect("创建评测临时工作区");
    path
}

/// 把场景 fixture 写入工作区目录。
pub fn write_workspace(workspace: &Path, scenario: &EvalScenario) -> std::io::Result<()> {
    fs::create_dir_all(workspace)?;
    for (relative, content) in &scenario.workspace_files {
        let target = workspace.join(relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(target, content)?;
    }
    Ok(())
}

/// 按评测默认选项与场景覆盖构造 Harness 设置。
pub fn eval_settings(scenario: &EvalScenario) -> HarnessSettings {
    let mut settings = EvalRunnerOptions::default().base_settings;
    scenario
        .apply_settings(&mut settings)
        .expect("场景设置应合法");
    settings
}

/// 创建场景隔离的内存仓储。
pub async fn create_repositories() -> Repositories {
    InMemoryEvalStoreFactory
        .create()
        .await
        .expect("创建评测内存仓储")
}

/// 注册临时项目并创建评测会话，返回会话标识。
pub async fn create_session(
    repositories: &Repositories,
    scenario: &EvalScenario,
    workspace: &Path,
) -> String {
    let project = repositories
        .projects
        .add_project(
            workspace.to_string_lossy().into_owned(),
            EVAL_PROJECT_NAME.to_owned(),
        )
        .await
        .expect("注册评测项目");
    let session = repositories
        .sessions
        .create_session(CreateSessionParams {
            project_id: project.id,
            title: scenario.id.clone(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建评测会话");
    session.id
}

/// 用生产 AgentLoop 与注入的 Provider 装配评测运行单元。
pub fn build_loop(
    repositories: &Repositories,
    provider: Arc<dyn ChatProvider>,
    settings: HarnessSettings,
) -> StateMachineAgentLoop {
    StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider,
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(settings),
        hooks: Arc::new(HookRegistry::empty()),
    })
}

/// 在给定工作区运行场景并返回 turn 结果（用于录制与契约验证）。
pub async fn run_scenario_with_provider(
    scenario: &EvalScenario,
    workspace: &Path,
    provider: Arc<dyn ChatProvider>,
) -> Result<TurnStartResult, HarnessError> {
    let repositories = create_repositories().await;
    let session_id = create_session(&repositories, scenario, workspace).await;
    let driver = build_loop(&repositories, provider, eval_settings(scenario));
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, scenario.prompt.clone(), cancel)
        .await
}

/// 用脚本化响应录制单个场景 cassette，返回本次录制使用的工作区路径。
pub async fn record_cassette(
    store: Arc<dyn CassetteStore>,
    scenario: &EvalScenario,
    responses: Vec<ChatResponse>,
) -> Result<PathBuf, String> {
    let workspace = temp_workspace(&format!("{RECORD_WORKSPACE_PREFIX}-{}", scenario.id));
    write_workspace(&workspace, scenario).map_err(|error| error.to_string())?;
    let id = CassetteId::new(scenario.cassette.clone()).map_err(|error| error.to_string())?;
    let mock = Arc::new(MockProvider::new(responses));
    let provider: Arc<dyn ChatProvider> = Arc::new(CassetteProvider::record_with(
        store,
        id,
        mock,
        Arc::new(PathSubstitutionCanonicalizer::for_workspace(&workspace)),
    ));
    match run_scenario_with_provider(scenario, &workspace, provider).await {
        Ok(result) if result.status == TurnResultStatus::Completed => Ok(workspace),
        Ok(result) => Err(format!(
            "录制场景 {} 未完成：{:?}",
            scenario.id, result.status
        )),
        Err(error) => Err(format!("录制场景 {} 失败：{error}", scenario.id)),
    }
}

/// 构造带固定用量的最终文本响应。
pub fn final_text(content: &str) -> ChatResponse {
    ChatResponse {
        content: Some(content.to_owned()),
        usage: recorded_usage(),
        finish_reason: Some("stop".to_owned()),
        ..ChatResponse::default()
    }
}

/// 返回内置 4 个场景的脚本化模型响应序列。
pub fn scripted_responses(scenario_id: &str) -> Vec<ChatResponse> {
    match scenario_id {
        SCENARIO_CODE_FIX => vec![
            tool_call("call-read", "read_file", r#"{"path":"calc.py"}"#),
            tool_call(
                "call-edit",
                "edit_file",
                r#"{"path":"calc.py","old_string":"return a - b","new_string":"return a + b"}"#,
            ),
            final_text("已修复 calc.py：add 函数现在返回 a + b。"),
        ],
        SCENARIO_READONLY_QA => vec![
            tool_call("call-read", "read_file", r#"{"path":"README.md"}"#),
            final_text("根据 README.md，OpenCreative 支持 CLI、桌面端与 Agent SDK 三种入口。"),
        ],
        SCENARIO_APPROVAL_WRITE => vec![
            tool_call(
                "call-write",
                "write_file",
                r#"{"path":"notes/result.txt","content":"done"}"#,
            ),
            final_text("已写入 notes/result.txt，内容为 done。"),
        ],
        SCENARIO_LONG_COMPACTION => vec![
            tool_call("call-read", "read_file", r#"{"path":"notes.md"}"#),
            final_text("历史对话摘要：用户要求阅读 notes.md 并完成阶段性总结。"),
            final_text("根据 notes.md，阶段结论是：先完成核心 Harness，再接入客户端。"),
        ],
        other => panic!("未知评测场景：{other}"),
    }
}

fn tool_call(id: &str, name: &str, arguments: &str) -> ChatResponse {
    ChatResponse {
        tool_calls: vec![ProviderToolCall {
            id: id.to_owned(),
            name: name.to_owned(),
            arguments: arguments.to_owned(),
        }],
        usage: recorded_usage(),
        finish_reason: Some("tool_calls".to_owned()),
        ..ChatResponse::default()
    }
}

fn recorded_usage() -> TokenUsage {
    TokenUsage {
        input_tokens: RECORDED_INPUT_TOKENS,
        output_tokens: RECORDED_OUTPUT_TOKENS,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
    }
}
