//! 权限模式与声明式规则配置：可序列化、可校验、按作用域叠加。

use serde::{Deserialize, Serialize};

use oc_protocol::tools;

use super::rules::PolicyRule;
use super::scope::PolicyRuleScope;
use super::subject::PolicySubject;
use super::types::{PolicyAction, PolicyObligations};

/// 单个工具最多可配置的权限规则条数。
pub const MAX_PERMISSION_RULES: usize = 256;
/// 规则优先级绝对值上限，避免模式预设被普通规则意外覆盖。
pub const MAX_PERMISSION_RULE_PRIORITY: i32 = 100;
/// 权限规则原因最大字符数。
pub const MAX_PERMISSION_REASON_CHARS: usize = 256;

const MODE_DEFAULT: &str = "default";
const MODE_ACCEPT_EDITS: &str = "accept_edits";
const MODE_PLAN: &str = "plan";
const MODE_BYPASS: &str = "bypass";
/// 默认审批有效期（10 分钟）。
pub const DEFAULT_APPROVAL_TTL_MS: u64 = 600_000;
/// 审批有效期上限（24 小时）。
pub const MAX_APPROVAL_TTL_MS: u64 = 86_400_000;

/// 会话权限模式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionMode {
    /// 按规则与风险等级默认评估。
    #[default]
    Default,
    /// 自动允许 `write_file` / `edit_file`，其他规则不变。
    AcceptEdits,
    /// 计划模式：拒绝工作区变更与命令执行，只允许只读操作。
    Plan,
    /// 绕过审批与默认规则，但显式 deny 规则与安全护栏仍然生效。
    Bypass,
}

impl PermissionMode {
    /// 稳定配置字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => MODE_DEFAULT,
            Self::AcceptEdits => MODE_ACCEPT_EDITS,
            Self::Plan => MODE_PLAN,
            Self::Bypass => MODE_BYPASS,
        }
    }

    /// 解析配置字符串。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            MODE_DEFAULT => Some(Self::Default),
            MODE_ACCEPT_EDITS => Some(Self::AcceptEdits),
            MODE_PLAN => Some(Self::Plan),
            MODE_BYPASS => Some(Self::Bypass),
            _ => None,
        }
    }
}

/// 规则作用域配置；`None` 字段表示通配。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PermissionScopeConfig {
    /// 项目 ID。
    pub project_id: Option<String>,
    /// 模式 ID。
    pub mode: Option<String>,
    /// Agent Profile ID。
    pub agent_profile: Option<String>,
    /// 会话 ID。
    pub session_id: Option<String>,
}

/// 规则匹配主体配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum PermissionSubjectConfig {
    /// 任意工具。
    AnyTool,
    /// 指定工具。
    Tool {
        /// 工具名。
        tool: String,
    },
    /// 指定工具路径参数前缀。
    ToolPathPrefix {
        /// 工具名。
        tool: String,
        /// 路径前缀。
        prefix: String,
    },
    /// 命令程序与参数前缀。
    CommandPrefix {
        /// 可执行文件名。
        program: String,
        /// 参数前缀。
        #[serde(default)]
        args_prefix: Vec<String>,
    },
}

/// 单条声明式权限规则。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PermissionRuleConfig {
    /// 规则唯一标识。
    pub id: String,
    /// 匹配主体。
    pub subject: PermissionSubjectConfig,
    /// 作用域约束。
    #[serde(default)]
    pub scope: PermissionScopeConfig,
    /// 处置动作。
    pub effect: PolicyAction,
    /// 优先级（越大越优先）。
    #[serde(default)]
    pub priority: i32,
    /// 可读原因；省略时由规则 id 生成。
    #[serde(default)]
    pub reason: Option<String>,
    /// 审批有效期（毫秒），仅对 ask 生效。
    #[serde(default)]
    pub approval_ttl_ms: Option<u64>,
}

impl PermissionRuleConfig {
    /// 转换为运行时策略规则。
    pub fn to_rule(&self) -> PolicyRule {
        let subject = match &self.subject {
            PermissionSubjectConfig::AnyTool => PolicySubject::AnyTool,
            PermissionSubjectConfig::Tool { tool } => PolicySubject::Tool(tool.clone()),
            PermissionSubjectConfig::ToolPathPrefix { tool, prefix } => {
                PolicySubject::ToolPathPrefix {
                    tool: tool.clone(),
                    prefix: prefix.clone(),
                }
            }
            PermissionSubjectConfig::CommandPrefix {
                program,
                args_prefix,
            } => PolicySubject::CommandPrefix {
                program: program.clone(),
                args_prefix: args_prefix.clone(),
            },
        };
        PolicyRule {
            id: self.id.clone(),
            scope: PolicyRuleScope {
                project_id: self.scope.project_id.clone(),
                mode: self.scope.mode.clone(),
                agent_profile: self.scope.agent_profile.clone(),
                session_id: self.scope.session_id.clone(),
            },
            subject,
            effect: self.effect,
            priority: self.priority,
            obligations: PolicyObligations {
                approval_ttl_ms: self.approval_ttl_ms,
                ..PolicyObligations::default()
            },
            reason: self
                .reason
                .clone()
                .unwrap_or_else(|| format!("权限规则 {}", self.id)),
        }
    }
}

/// 权限配置集合：模式与规则列表。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PermissionSettings {
    /// 当前权限模式。
    pub mode: PermissionMode,
    /// 声明式规则列表。
    pub rules: Vec<PermissionRuleConfig>,
    /// 审批请求默认有效期（毫秒）。
    pub approval_ttl_ms: u64,
}

impl Default for PermissionSettings {
    fn default() -> Self {
        Self {
            mode: PermissionMode::Default,
            rules: Vec::new(),
            approval_ttl_ms: DEFAULT_APPROVAL_TTL_MS,
        }
    }
}

impl PermissionSettings {
    /// 校验规则数量、唯一性、字段与优先级范围。
    pub fn validate(&self) -> Result<(), PermissionSettingsError> {
        if self.rules.len() > MAX_PERMISSION_RULES {
            return Err(PermissionSettingsError::TooManyRules(self.rules.len()));
        }
        if self.approval_ttl_ms == 0 || self.approval_ttl_ms > MAX_APPROVAL_TTL_MS {
            return Err(PermissionSettingsError::InvalidApprovalTtl);
        }
        let mut seen = std::collections::BTreeSet::new();
        for rule in &self.rules {
            validate_rule(rule)?;
            if !seen.insert(rule.id.as_str()) {
                return Err(PermissionSettingsError::DuplicateRuleId(rule.id.clone()));
            }
        }
        Ok(())
    }
}

fn validate_rule(rule: &PermissionRuleConfig) -> Result<(), PermissionSettingsError> {
    if rule.id.trim().is_empty() {
        return Err(PermissionSettingsError::EmptyRuleId);
    }
    if rule.priority.abs() > MAX_PERMISSION_RULE_PRIORITY {
        return Err(PermissionSettingsError::PriorityOutOfRange(rule.priority));
    }
    if rule.approval_ttl_ms == Some(0) {
        return Err(PermissionSettingsError::InvalidApprovalTtl);
    }
    if let Some(reason) = &rule.reason
        && reason.chars().count() > MAX_PERMISSION_REASON_CHARS
    {
        return Err(PermissionSettingsError::ReasonTooLong);
    }
    validate_subject(&rule.subject)?;
    validate_scope(&rule.scope)
}

fn validate_subject(subject: &PermissionSubjectConfig) -> Result<(), PermissionSettingsError> {
    match subject {
        PermissionSubjectConfig::AnyTool => Ok(()),
        PermissionSubjectConfig::Tool { tool } => validate_non_empty(tool, "tool"),
        PermissionSubjectConfig::ToolPathPrefix { tool, prefix } => {
            validate_non_empty(tool, "tool")?;
            validate_non_empty(prefix, "prefix")
        }
        PermissionSubjectConfig::CommandPrefix { program, .. } => {
            validate_non_empty(program, "program")
        }
    }
}

fn validate_scope(scope: &PermissionScopeConfig) -> Result<(), PermissionSettingsError> {
    for (name, value) in [
        ("project_id", &scope.project_id),
        ("mode", &scope.mode),
        ("agent_profile", &scope.agent_profile),
        ("session_id", &scope.session_id),
    ] {
        if let Some(value) = value
            && value.trim().is_empty()
        {
            return Err(PermissionSettingsError::EmptyScopeField(name));
        }
    }
    Ok(())
}

fn validate_non_empty(value: &str, field: &'static str) -> Result<(), PermissionSettingsError> {
    if value.trim().is_empty() {
        Err(PermissionSettingsError::EmptySubjectField(field))
    } else {
        Ok(())
    }
}

/// 权限配置校验错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PermissionSettingsError {
    /// 规则数量超过上限。
    #[error("权限规则数量 {0} 超过上限 {MAX_PERMISSION_RULES}")]
    TooManyRules(usize),
    /// 规则 id 为空。
    #[error("权限规则 id 不能为空")]
    EmptyRuleId,
    /// 规则 id 重复。
    #[error("权限规则 id 重复：{0}")]
    DuplicateRuleId(String),
    /// 匹配主体字段为空。
    #[error("权限规则主体字段 {0} 不能为空")]
    EmptySubjectField(&'static str),
    /// 作用域字段为空。
    #[error("权限规则作用域字段 {0} 不能为空")]
    EmptyScopeField(&'static str),
    /// 优先级超出范围。
    #[error("权限规则优先级 {0} 超出 +/-{MAX_PERMISSION_RULE_PRIORITY} 范围")]
    PriorityOutOfRange(i32),
    /// 审批 TTL 非法。
    #[error("权限规则 approval_ttl_ms 必须大于 0")]
    InvalidApprovalTtl,
    /// 原因文本过长。
    #[error("权限规则原因不能超过 {MAX_PERMISSION_REASON_CHARS} 个字符")]
    ReasonTooLong,
}

/// 供默认规则构造引用的编辑工具名列表。
pub(super) const EDIT_TOOLS: [&str; 2] = [tools::WRITE_FILE, tools::EDIT_FILE];
