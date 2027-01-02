//! 工具执行请求、记录与异步结果类型。

use std::collections::BTreeSet;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use crate::config_system::EffectiveScope;
use crate::harness::model_policy::ModelExecutionPolicy;
use crate::harness::policy::{PolicyDecision, PolicyScope};
use crate::harness::provider::ProviderToolCall;
use crate::harness::settings::HarnessSettings;
use crate::harness::tools::{PinnedTool, ToolActivation, ToolOutput};

/// 工具执行管线异步结果类型。
pub type ToolExecutionFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 工具解析方式。
///
/// Driver 在模型步捕获工具快照后必须使用 [`Self::Pinned`] 或 [`Self::Unavailable`]，
/// 只有独立嵌入/测试调用方可以使用 [`Self::Registry`] 实时解析。
#[derive(Debug, Clone)]
pub enum ToolBinding {
    /// 执行模型请求时固定的工具实例。
    Pinned(PinnedTool),
    /// 从执行器注入的实时注册表解析（仅独立测试/嵌入入口）。
    Registry,
    /// 模型请求的工具不在本步骤快照中，直接拒绝。
    Unavailable,
}

/// 工具执行事件的写入策略。
///
/// 普通 Agent 工具调用由执行器记录 `ToolCallStarted`；用户显式发起的 Shell
/// 由 `UserShell` 适配器在完成后统一记录 `ToolCallCompleted`，避免没有对应
/// 完成事件的幽灵工具卡片与重复事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolEventPolicy {
    /// 执行器在进入执行环境后写入 `ToolCallStarted`。
    RecordStarted,
    /// 调用方自行负责持久化工具生命周期事件。
    CallerManaged,
}

/// 一次工具执行请求。
#[derive(Debug, Clone)]
pub struct ToolExecutionRequest {
    /// 所属会话。
    pub session_id: String,
    /// 会话工作目录。
    pub cwd: PathBuf,
    /// 会话显式授权的附加工作目录。
    pub additional_dirs: Vec<PathBuf>,
    /// 所属 run。
    pub run_id: String,
    /// 所属 turn。
    pub turn_id: String,
    /// 工具调用序号。
    pub call_index: u32,
    /// 模型发起的工具调用。
    pub call: ProviderToolCall,
    /// 工具解析方式（步骤快照绑定）。
    pub tool_binding: ToolBinding,
    /// 策略作用域上下文。
    pub policy_scope: PolicyScope,
    /// 配置中心作用域上下文。
    pub effective_scope: EffectiveScope,
    /// 审批绑定的 controller 租约 epoch。
    pub controller_epoch: Option<u64>,
    /// 当前 turn 生效的工具白名单；`None` 表示不限制。
    pub allowed_tools: Option<Arc<BTreeSet<String>>>,
    /// 当前 turn 的延迟工具激活状态。
    pub tool_activation: Arc<dyn ToolActivation>,
    /// 当前会话的委派深度；顶层会话为 0，子代理会话大于 0。
    pub delegation_depth: u32,
    /// 本 turn 解析后的会话作用域设置快照（含项目/模式/画像/会话覆盖）。
    pub settings: Arc<HarnessSettings>,
    /// 当前模型步的模型策略快照。
    pub current_model_policy: Option<ModelExecutionPolicy>,
    /// 当前 Provider 名称（用于工具 Hook 作用域匹配）。
    pub provider: Option<String>,
    /// 当前 Provider 协议标识（用于工具 Hook 作用域匹配）。
    pub protocol: Option<String>,
    /// 工具生命周期事件写入策略。
    pub event_policy: ToolEventPolicy,
}

/// 一次工具执行的完整记录。
#[derive(Debug, Clone, PartialEq)]
pub struct ToolExecutionRecord {
    /// 返回给模型/会话的输出。
    pub output: ToolOutput,
    /// 命中的策略决策。
    pub policy: PolicyDecision,
    /// 关联审批请求标识。
    pub approval_id: Option<String>,
    /// 稳定状态文本。
    pub status: String,
    /// 工具 Hook 注入的附加上下文（由 Loop 合并进系统提示词）。
    pub hook_context: Vec<String>,
}
