//! 单次 Turn 循环内的共享可变状态 `LoopState` 与生效模型/工具白名单计算。

use std::path::PathBuf;
use std::sync::Arc;

use oc_protocol::Session;

use crate::harness::model_policy::{ModelExecutionPolicy, ModelSelectionSource};
use crate::harness::provider::ProviderToolCall;
use crate::harness::recovery::RecoveryState;
use crate::harness::settings::HarnessSettings;
use crate::harness::tool_executor::ToolExecutionRecord;
use crate::harness::tools::{StepToolCatalog, ToolActivation};

use super::context_step::BackgroundCompaction;
use super::step::StepRuntime;
use super::types::TurnMeta;

pub(super) const HOOK_CONTEXT_HEADER: &str = "\n\n# Harness Hook Context\n";
/// 只读发现原语：技能白名单收窄工具时仍允许发现/加载技能与延迟工具。
const DISCOVERY_TOOLS: [&str; 3] = [
    oc_protocol::tools::LOAD_SKILL,
    oc_protocol::tools::SKILL_SEARCH,
    oc_protocol::tools::TOOL_SEARCH,
];

/// 已加载 Skill 的工具约束作用域。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ActiveSkillScope {
    pub(super) name: String,
    pub(super) allowed_tools: Vec<String>,
    pub(super) model: Option<String>,
}

/// 单次 turn 循环内的共享可变状态。
pub(super) struct LoopState<'a> {
    pub(super) session: &'a Session,
    pub(super) meta: TurnMeta<'a>,
    /// 本步全部 Provider 工具调用；`ToolTicket::call_index` 始终按此列表下标解释。
    /// 执行过程中不得删除元素，否则后续 ticket 的下标会错位。
    pub(super) pending_tool_calls: Vec<ProviderToolCall>,
    /// 本步已完成的调用 id；快照据此过滤未完成项。
    pub(super) completed_tool_calls: Vec<String>,
    /// 本步已进入执行批次的调用 id（用于失败/取消时的结果结算）。
    pub(super) started_tool_calls: std::collections::BTreeSet<String>,
    /// 本模型步固定的工具快照。
    pub(super) step_tools: Option<Arc<StepToolCatalog>>,
    /// 当前逻辑 Step 的运行期信息；`None` 表示尚未写 StepStarted。
    pub(super) step_runtime: Option<StepRuntime>,
    /// UserPromptSubmit Hook 注入的附加上下文。
    pub(super) hook_context: Vec<String>,
    /// 本 turn 生效的工作目录（会话 cwd 或 worktree cwd 覆盖）。
    pub(super) cwd: PathBuf,
    /// 本 turn 显式授权的附加工作目录（仅影响工具与绝对路径 `@file`）。
    pub(super) additional_dirs: Vec<PathBuf>,
    /// 本 turn 开始时捕获的设置快照；整个 turn 内保持不变。
    pub(super) settings: Arc<HarnessSettings>,
    /// 本 turn 的错误恢复状态。
    pub(super) recovery: RecoveryState,
    /// 本 turn 生效的模式/画像工具白名单；`None` 表示不限制。
    pub(super) allowed_tools: Option<Vec<String>>,
    /// 本 turn 工具访问过的子目录集合，用于按需加载嵌套指令文件。
    pub(super) instruction_dirs: std::collections::BTreeSet<PathBuf>,
    /// 本 turn 瞬时事件序号（仅排序/去重，不落库）。
    pub(super) transient_seq: u64,
    /// 本轮已加载的 Skill；用于收窄模型可见工具与执行前校验。
    pub(super) active_skills: Vec<ActiveSkillScope>,
    /// 本 turn 的延迟工具激活集合；turn 结束自动释放（方案 B，不持久化）。
    pub(super) tool_activation: Arc<dyn ToolActivation>,
    /// 本 turn 已执行的非 `get_goal` 工具调用数；用于目标无进展判定。
    pub(super) progress_tool_calls: u32,
    /// 刚完成工具批次且尚未跨过下一次模型调用安全边界。
    pub(super) steer_boundary_ready: bool,
    /// 子代理或显式模型策略；普通 turn 为 `None`。
    pub(super) model_policy: Option<ModelExecutionPolicy>,
    /// 本 turn 是否已触发 `EnvironmentResolved` Hook。
    pub(super) environment_event_emitted: bool,
    /// 本 turn 已触发 `InstructionsLoaded` 的指令文件路径。
    pub(super) emitted_instruction_paths: std::collections::BTreeSet<String>,
    /// 流式推测执行复用的工具票据（按 call_index）。
    pub(super) prefetched_tickets: std::collections::BTreeMap<u32, oc_protocol::ToolTicket>,
    /// 流式推测执行完成、等待正常结算点落库的工具记录（按 call_index）。
    pub(super) prefetched_tool_results: std::collections::BTreeMap<u32, ToolExecutionRecord>,
    /// 在途的后台异步压缩任务；汇合点前随状态持有并在结束时中止。
    pub(super) background_compaction: Option<BackgroundCompaction>,
}

impl LoopState<'_> {
    /// 当前生效模型：恢复 fallback 已切换时以 fallback 为准，否则最近加载的 Skill 覆盖优先。
    ///
    /// 不变量：技能覆盖模型失败并触发 fallback 后，不得再被技能覆盖切回已失败模型，
    /// 否则恢复策略会在同一失败模型上反复重试。
    pub(super) fn effective_model(&self) -> &str {
        if let Some(policy) = &self.model_policy {
            if policy.allow_model_fallback && self.recovery.switched_model() {
                return self.recovery.model();
            }
            if policy.allow_skill_model_override
                && let Some(model) = self
                    .active_skills
                    .iter()
                    .rev()
                    .find_map(|skill| skill.model.as_deref())
            {
                return model;
            }
            return &policy.model;
        }
        if self.recovery.switched_model() {
            return self.recovery.model();
        }
        self.active_skills
            .iter()
            .rev()
            .find_map(|skill| skill.model.as_deref())
            .unwrap_or_else(|| self.recovery.model())
    }

    /// 当前模型步的模型策略快照；供子代理工具继承调用时刻模型与锁定标记。
    pub(super) fn current_model_policy(&self) -> ModelExecutionPolicy {
        let model = self.effective_model().to_owned();
        match &self.model_policy {
            Some(policy) => ModelExecutionPolicy {
                model,
                ..policy.clone()
            },
            None => ModelExecutionPolicy {
                model,
                source: ModelSelectionSource::InheritedParent,
                parent_model: None,
                allow_model_fallback: true,
                allow_skill_model_override: true,
            },
        }
    }

    /// 是否允许过载时切换 fallback 模型。
    pub(super) fn allow_model_fallback(&self) -> bool {
        self.model_policy
            .as_ref()
            .is_none_or(|policy| policy.allow_model_fallback)
    }

    /// 组装本模型步生效的系统提示词：装配结果 + Hook 注入上下文。
    pub(super) fn system_prompt(&self, base: &str) -> String {
        let mut prompt = base.to_owned();
        for context in &self.hook_context {
            prompt.push_str(HOOK_CONTEXT_HEADER);
            prompt.push_str(context);
        }
        prompt
    }

    /// 计算本轮生效的工具白名单：模式/画像白名单 ∩ 已加载 Skill 白名单并集。
    ///
    /// 发现原语（`load_skill`/`skill_search`/`tool_search`）始终保留；它们只读，
    /// 且搜索结果仍按本白名单过滤，不会暴露白名单外的工具或技能正文。
    pub(super) fn effective_allowed_tools(&self) -> Option<Vec<String>> {
        let restricted: Vec<&ActiveSkillScope> = self
            .active_skills
            .iter()
            .filter(|skill| !skill.allowed_tools.is_empty())
            .collect();
        if restricted.is_empty() {
            return self.allowed_tools.clone();
        }
        let mut allowed: std::collections::BTreeSet<String> = restricted
            .iter()
            .flat_map(|skill| skill.allowed_tools.iter().cloned())
            .collect();
        for tool in DISCOVERY_TOOLS {
            allowed.insert(tool.to_owned());
        }
        if let Some(mode_allowed) = &self.allowed_tools {
            allowed.retain(|tool| {
                mode_allowed.contains(tool) || DISCOVERY_TOOLS.contains(&tool.as_str())
            });
        }
        Some(allowed.into_iter().collect())
    }
}
