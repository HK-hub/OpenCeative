//! 评测领域类型：套件、场景、设置覆盖、断言、结果与报告。

use std::collections::BTreeMap;
use std::path::{Component, Path};

use serde::{Deserialize, Serialize};

use crate::harness::provider::CassetteId;
use crate::harness::settings::HarnessSettings;

use super::trials::{EvalTrialSummary, EvalTrials};

/// 场景标识最大字符数。
pub const MAX_SCENARIO_ID_CHARS: usize = 64;
/// 场景名称最大字符数。
pub const MAX_SCENARIO_NAME_CHARS: usize = 200;
/// 场景描述最大字符数。
pub const MAX_SCENARIO_DESCRIPTION_CHARS: usize = 2_000;
/// 提示词最大字符数。
pub const MAX_PROMPT_CHARS: usize = 64 * 1024;
/// 单个工作区文件最大字节数。
pub const MAX_WORKSPACE_FILE_BYTES: usize = 512 * 1024;
/// 场景工作区文件数量上限。
pub const MAX_WORKSPACE_FILES: usize = 64;
/// 相对路径最大字符数。
const MAX_RELATIVE_PATH_CHARS: usize = 512;

/// 评测套件：一组可离线复现的场景。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalSuite {
    /// 套件名称。
    pub name: String,
    /// 场景列表（按 id 排序）。
    pub scenarios: Vec<EvalScenario>,
}

/// 单个评测场景。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalScenario {
    /// 场景标识（目录名，仅 `[A-Za-z0-9_-]`）。
    pub id: String,
    /// 展示名称。
    pub name: String,
    /// 场景说明。
    pub description: String,
    /// 用户提示词。
    pub prompt: String,
    /// 可选模型覆盖（覆盖 `HarnessSettings::default_model`）。
    pub model: Option<String>,
    /// 运行期 Harness 设置覆盖。
    pub settings: EvalSettingsOverride,
    /// 回放使用的 cassette 标识。
    pub cassette: String,
    /// 初始工作区文件（相对路径 → 文本内容）。
    pub workspace_files: BTreeMap<String, String>,
    /// 声明式断言。
    pub assertions: EvalAssertions,
    /// 重复试验、pass@k 与 judge 配置。
    pub trials: EvalTrials,
}

impl EvalScenario {
    /// 校验场景字段与工作区/断言路径安全。
    pub fn validate(&self) -> Result<(), EvalError> {
        validate_scenario_id(&self.id)?;
        validate_text_field(&self.name, MAX_SCENARIO_NAME_CHARS, "name")?;
        if self.description.chars().count() > MAX_SCENARIO_DESCRIPTION_CHARS {
            return Err(EvalError::InvalidScenario(format!(
                "场景 {} 的 description 超过 {MAX_SCENARIO_DESCRIPTION_CHARS} 字符",
                self.id
            )));
        }
        if self.prompt.trim().is_empty() || self.prompt.chars().count() > MAX_PROMPT_CHARS {
            return Err(EvalError::InvalidScenario(format!(
                "场景 {} 的 prompt 必须非空且不超过 {MAX_PROMPT_CHARS} 字符",
                self.id
            )));
        }
        if let Some(model) = &self.model
            && (model.trim().is_empty()
                || model.trim() != model
                || model.chars().any(char::is_control))
        {
            return Err(EvalError::InvalidScenario(format!(
                "场景 {} 的 model 无效",
                self.id
            )));
        }
        CassetteId::new(self.cassette.clone()).map_err(|_| {
            EvalError::InvalidScenario(format!("场景 {} 的 cassette 标识无效", self.id))
        })?;
        if self.workspace_files.len() > MAX_WORKSPACE_FILES {
            return Err(EvalError::InvalidScenario(format!(
                "场景 {} 的工作区文件超过 {MAX_WORKSPACE_FILES} 个",
                self.id
            )));
        }
        for (path, content) in &self.workspace_files {
            validate_workspace_relative_path(path)?;
            if content.len() > MAX_WORKSPACE_FILE_BYTES {
                return Err(EvalError::InvalidScenario(format!(
                    "场景 {} 的工作区文件 {path} 超过 {MAX_WORKSPACE_FILE_BYTES} 字节",
                    self.id
                )));
            }
        }
        for file in &self.assertions.expected_files {
            validate_workspace_relative_path(&file.path)?;
        }
        self.trials.validate()?;
        Ok(())
    }

    /// 把模型与设置覆盖应用到 Harness 设置并执行完整校验。
    pub fn apply_settings(&self, settings: &mut HarnessSettings) -> Result<(), EvalError> {
        if let Some(model) = &self.model {
            settings.default_model = model.clone();
        }
        self.settings.apply_to(settings);
        settings
            .validate()
            .map_err(|error| EvalError::Settings(error.to_string()))
    }
}

/// 场景对 Harness 设置的受控覆盖（仅评测相关旋钮）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EvalSettingsOverride {
    /// 是否启用自动压缩。
    pub auto_compact: Option<bool>,
    /// 上下文窗口估算上限（token）。
    pub context_window_tokens: Option<u64>,
    /// 输出预留 token。
    pub reserve_tokens: Option<u64>,
    /// 压缩保留最近消息的 token 预算。
    pub keep_recent_tokens: Option<u64>,
    /// 压缩摘要输入最大字符数。
    pub max_compaction_input_chars: Option<usize>,
}

impl EvalSettingsOverride {
    /// 把已设置字段写入 Harness 设置；未设置字段保持默认值。
    pub fn apply_to(&self, settings: &mut HarnessSettings) {
        if let Some(auto_compact) = self.auto_compact {
            settings.auto_compact = auto_compact;
        }
        if let Some(context_window_tokens) = self.context_window_tokens {
            settings.context_window_tokens = context_window_tokens;
        }
        if let Some(reserve_tokens) = self.reserve_tokens {
            settings.reserve_tokens = reserve_tokens;
        }
        if let Some(keep_recent_tokens) = self.keep_recent_tokens {
            settings.keep_recent_tokens = keep_recent_tokens;
        }
        if let Some(max_compaction_input_chars) = self.max_compaction_input_chars {
            settings.max_compaction_input_chars = max_compaction_input_chars;
        }
    }
}

/// 期望文件断言：文件必须存在，且可选要求包含指定文本。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectedFile {
    /// 相对工作区路径。
    pub path: String,
    /// 可选必须包含的文本片段。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contains: Option<String>,
}

/// 场景断言集合。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EvalAssertions {
    /// 最终回复必须包含的全部文本片段。
    pub final_response_contains: Vec<String>,
    /// 必须存在（且可选包含指定文本）的工作区文件。
    pub expected_files: Vec<ExpectedFile>,
    /// 必须调用过的工具名。
    pub required_tools: Vec<String>,
    /// 禁止调用的工具名。
    pub forbidden_tools: Vec<String>,
    /// 必须出现的事件类型稳定名（如 `context_compacted`）。
    pub required_events: Vec<String>,
    /// 允许的最大模型调用次数。
    pub max_model_calls: Option<u32>,
    /// 允许的最大工具调用次数。
    pub max_tool_calls: Option<u32>,
    /// 允许的最大累计成本（micro-USD）。
    pub max_cost_micros: Option<u64>,
}

/// 单场景评测结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalScenarioResult {
    /// 场景标识。
    pub scenario_id: String,
    /// 场景名称。
    pub name: String,
    /// 是否全部断言通过。
    pub passed: bool,
    /// 失败原因列表（为空表示通过）。
    pub failures: Vec<String>,
    /// 模型调用次数（含压缩摘要调用）。
    pub model_calls: u32,
    /// 工具调用次数。
    pub tool_calls: u32,
    /// 输入 token 总数。
    pub input_tokens: u64,
    /// 输出 token 总数。
    pub output_tokens: u64,
    /// 缓存读取 token 总数。
    pub cache_read_tokens: u64,
    /// 缓存写入 token 总数。
    pub cache_write_tokens: u64,
    /// 估算成本（micro-USD）。
    pub cost_micros: u64,
    /// 场景墙钟耗时（毫秒）。
    pub latency_ms: u64,
    /// 重复试验与 judge 汇总。
    pub trial_summary: EvalTrialSummary,
}

impl EvalScenarioResult {
    /// 场景在执行前失败（配置/加载/存储错误）时的零指标结果。
    pub fn failed(scenario: &EvalScenario, reason: impl Into<String>) -> Self {
        Self {
            scenario_id: scenario.id.clone(),
            name: scenario.name.clone(),
            passed: false,
            failures: vec![reason.into()],
            model_calls: 0,
            tool_calls: 0,
            input_tokens: 0,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            cost_micros: 0,
            latency_ms: 0,
            trial_summary: EvalTrialSummary {
                trials: scenario.trials.trials,
                passed: 0,
                pass_at_k: scenario.trials.pass_at_k.map(|_| 0.0),
                judge: None,
            },
        }
    }
}

/// 评测报告。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalReport {
    /// 套件名称。
    pub suite: String,
    /// 每场景结果（顺序与套件一致）。
    pub results: Vec<EvalScenarioResult>,
    /// 汇总指标。
    pub summary: EvalSummary,
}

/// 评测汇总指标。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalSummary {
    /// 场景总数。
    pub total: u32,
    /// 通过场景数。
    pub passed: u32,
    /// 失败场景数。
    pub failed: u32,
    /// 成功率（0.0..=1.0）。
    pub success_rate: f64,
    /// 模型调用总次数。
    pub total_model_calls: u64,
    /// 工具调用总次数。
    pub total_tool_calls: u64,
    /// 输入 token 总数。
    pub total_input_tokens: u64,
    /// 输出 token 总数。
    pub total_output_tokens: u64,
    /// 缓存读取 token 总数。
    pub total_cache_read_tokens: u64,
    /// 缓存写入 token 总数。
    pub total_cache_write_tokens: u64,
    /// 估算成本总数（micro-USD）。
    pub total_cost_micros: u64,
    /// 场景耗时 p50（毫秒，nearest-rank）。
    pub latency_p50_ms: u64,
    /// 场景耗时 p95（毫秒，nearest-rank）。
    pub latency_p95_ms: u64,
}

/// 评测错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EvalError {
    /// 场景或套件定义无效。
    #[error("评测场景无效：{0}")]
    InvalidScenario(String),
    /// 场景覆盖后的 Harness 设置无效。
    #[error("评测设置无效：{0}")]
    Settings(String),
    /// cassette 缺失、请求不匹配或未消费完。
    #[error("cassette 回放失败：{0}")]
    Cassette(String),
    /// 评测存储操作失败。
    #[error("评测存储失败：{0}")]
    Store(String),
    /// 评测工作区创建或写入失败。
    #[error("评测工作区失败：{0}")]
    Workspace(String),
    /// 评测被取消。
    #[error("评测已取消")]
    Cancelled,
    /// SLO 阈值配置无效或报告未满足 SLO。
    #[error("评测 SLO 错误：{0}")]
    Slo(String),
    /// judge 调用或解析失败。
    #[error("评测 judge 失败：{0}")]
    Judge(String),
}

/// 校验场景标识：非空、不超过上限且仅含 `[A-Za-z0-9_-]`。
pub fn validate_scenario_id(id: &str) -> Result<(), EvalError> {
    let valid = !id.is_empty()
        && id.len() <= MAX_SCENARIO_ID_CHARS
        && id.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        });
    if valid {
        Ok(())
    } else {
        Err(EvalError::InvalidScenario(format!(
            "场景标识无效：{id:?}（仅允许字母、数字、下划线与连字符，且不超过 {MAX_SCENARIO_ID_CHARS} 字符）"
        )))
    }
}

/// 校验工作区/断言文件路径：必须是相对路径、仅包含普通路径段且不含 `..`。
pub fn validate_workspace_relative_path(path: &str) -> Result<(), EvalError> {
    if path.is_empty()
        || path.chars().count() > MAX_RELATIVE_PATH_CHARS
        || path.contains('\0')
        || Path::new(path).is_absolute()
    {
        return Err(EvalError::InvalidScenario(format!(
            "工作区路径无效：{path:?}"
        )));
    }
    let mut has_normal = false;
    for component in Path::new(path).components() {
        match component {
            Component::Normal(_) => has_normal = true,
            _ => {
                return Err(EvalError::InvalidScenario(format!(
                    "工作区路径必须为相对普通路径且禁止 `..`：{path:?}"
                )));
            }
        }
    }
    if has_normal {
        Ok(())
    } else {
        Err(EvalError::InvalidScenario(format!(
            "工作区路径无效：{path:?}"
        )))
    }
}

fn validate_text_field(value: &str, max_chars: usize, field: &str) -> Result<(), EvalError> {
    if value.trim().is_empty() || value.chars().count() > max_chars {
        return Err(EvalError::InvalidScenario(format!(
            "{field} 必须非空且不超过 {max_chars} 字符"
        )));
    }
    Ok(())
}
