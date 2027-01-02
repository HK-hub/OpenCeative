//! 策略评估的输入、输出、动作与义务值对象。

use std::path::PathBuf;
use std::sync::Arc;

use oc_protocol::ApprovalRisk;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::harness::execution::ExecutionEnvironmentKind;
use crate::harness::settings::HarnessSettings;

/// 策略引擎对一次工具调用的处置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyAction {
    /// 直接允许执行。
    Allow,
    /// 必须经过人工审批。
    Ask,
    /// 直接拒绝，不进入审批。
    Deny,
}

impl PolicyAction {
    /// 更严格程度的数值排序：deny > ask > allow。
    pub fn severity(self) -> u8 {
        match self {
            Self::Allow => 0,
            Self::Ask => 1,
            Self::Deny => 2,
        }
    }
}

/// 评估时的调用作用域上下文。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PolicyScope {
    /// 当前项目 ID。
    pub project_id: Option<String>,
    /// 当前模式 ID。
    pub mode: Option<String>,
    /// 当前 Agent Profile ID。
    pub agent_profile: Option<String>,
    /// 当前会话 ID。
    pub session_id: Option<String>,
}

/// 一次策略评估输入。
#[derive(Debug, Clone, PartialEq)]
pub struct PolicyInput {
    /// 工具名称。
    pub tool_name: String,
    /// 工具默认风险等级。
    pub risk: ApprovalRisk,
    /// 已解析的工具参数。
    pub arguments: Value,
    /// 会话工作目录。
    pub cwd: PathBuf,
    /// 会话显式授权的附加工作目录（策略护栏与路径解析共用同一授权根）。
    pub additional_dirs: Vec<PathBuf>,
    /// 当前作用域上下文。
    pub scope: PolicyScope,
    /// 本 turn 解析后的会话作用域设置快照；直接调用策略且未注入时使用全局快照。
    pub settings: Option<Arc<HarnessSettings>>,
}

impl PolicyInput {
    /// 构造评估输入。
    pub fn new(
        tool_name: impl Into<String>,
        risk: ApprovalRisk,
        arguments: Value,
        cwd: impl Into<PathBuf>,
        scope: PolicyScope,
    ) -> Self {
        Self {
            tool_name: tool_name.into(),
            risk,
            arguments,
            cwd: cwd.into(),
            additional_dirs: Vec::new(),
            scope,
            settings: None,
        }
    }

    /// 注入本 turn 的会话作用域设置快照，使权限模式与规则遵循项目/模式/会话覆盖。
    pub fn with_settings(mut self, settings: Arc<HarnessSettings>) -> Self {
        self.settings = Some(settings);
        self
    }

    /// 注入会话显式授权的附加工作目录。
    pub fn with_additional_dirs(mut self, additional_dirs: Vec<PathBuf>) -> Self {
        self.additional_dirs = additional_dirs;
        self
    }
}

/// 策略通过后附加的义务。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PolicyObligations {
    /// 要求的最低执行环境（`None` 表示不限制）。
    pub minimum_environment: Option<ExecutionEnvironmentKind>,
    /// 审批是否单次有效。
    pub single_use_approval: bool,
    /// 审批有效期（毫秒）。
    pub approval_ttl_ms: Option<u64>,
}

/// 策略评估结果，必须包含可解释原因与命中规则。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyDecision {
    /// 处置动作。
    pub action: PolicyAction,
    /// 人类可读原因。
    pub reason: String,
    /// 命中的规则标识。
    pub matched_rule: Option<String>,
    /// 附加义务。
    pub obligations: PolicyObligations,
}

impl PolicyDecision {
    /// 构造允许决策。
    pub fn allow(reason: impl Into<String>) -> Self {
        Self {
            action: PolicyAction::Allow,
            reason: reason.into(),
            matched_rule: None,
            obligations: PolicyObligations::default(),
        }
    }

    /// 构造询问审批决策。
    pub fn ask(reason: impl Into<String>) -> Self {
        Self {
            action: PolicyAction::Ask,
            reason: reason.into(),
            matched_rule: None,
            obligations: PolicyObligations::default(),
        }
    }

    /// 构造拒绝决策。
    pub fn deny(reason: impl Into<String>) -> Self {
        Self {
            action: PolicyAction::Deny,
            reason: reason.into(),
            matched_rule: None,
            obligations: PolicyObligations::default(),
        }
    }
}
