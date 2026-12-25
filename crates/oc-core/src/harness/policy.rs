//! 策略评估端口：声明式规则、Scope 匹配、护栏与责任链管道。
//!
//! 规则支持按工具名、路径前缀与命令前缀匹配，可按 project/mode/
//! agent_profile/session 作用域覆盖；冲突时遵循“显式 deny 优先、更具体
//! 规则优先、同级取更严格”，并返回命中规则与义务供 UI/审计解释。

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::harness::execution::ExecutionEnvironmentKind;

const RISK_LOW: &str = "低";
const RISK_MEDIUM: &str = "中";
const RISK_HIGH: &str = "高";
const CWD_PLACEHOLDER: &str = ".";
const DENY_PROGRAMS: [&str; 9] = [
    "format", "mkfs", "shutdown", "reboot", "poweroff", "halt", "diskpart", "fdisk", "parted",
];
const SHELL_PROGRAMS: [&str; 4] = ["cmd", "cmd.exe", "powershell", "powershell.exe"];
const DANGEROUS_SHELL_TOKENS: [&str; 4] =
    ["remove-item", "format-volume", "clear-disk", "rmdir /s"];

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
    /// 当前作用域上下文。
    pub scope: PolicyScope,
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
            scope,
        }
    }

    /// 仅用于工具名/风险的兼容评估输入。
    pub fn simple(tool_name: impl Into<String>, risk: ApprovalRisk) -> Self {
        Self::new(
            tool_name,
            risk,
            Value::Object(serde_json::Map::new()),
            CWD_PLACEHOLDER,
            PolicyScope::default(),
        )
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

/// 规则作用域约束；`None` 字段表示通配。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PolicyRuleScope {
    /// 项目 ID。
    pub project_id: Option<String>,
    /// 模式 ID。
    pub mode: Option<String>,
    /// Agent Profile ID。
    pub agent_profile: Option<String>,
    /// 会话 ID。
    pub session_id: Option<String>,
}

impl PolicyRuleScope {
    fn matches(&self, scope: &PolicyScope) -> bool {
        self.project_id
            .as_ref()
            .is_none_or(|required| scope.project_id.as_ref() == Some(required))
            && self
                .mode
                .as_ref()
                .is_none_or(|required| scope.mode.as_ref() == Some(required))
            && self
                .agent_profile
                .as_ref()
                .is_none_or(|required| scope.agent_profile.as_ref() == Some(required))
            && self
                .session_id
                .as_ref()
                .is_none_or(|required| scope.session_id.as_ref() == Some(required))
    }

    fn specificity(&self) -> usize {
        usize::from(self.project_id.is_some())
            + usize::from(self.mode.is_some())
            + usize::from(self.agent_profile.is_some())
            + usize::from(self.session_id.is_some())
    }
}

/// 规则匹配主体。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicySubject {
    /// 任意工具。
    AnyTool,
    /// 指定工具。
    Tool(String),
    /// 指定工具的 `path` 参数以该前缀开头。
    ToolPathPrefix {
        /// 工具名称。
        tool: String,
        /// 路径前缀。
        prefix: String,
    },
    /// `run_command` 的可执行文件与前缀参数匹配。
    CommandPrefix {
        /// 可执行文件名。
        program: String,
        /// 参数前缀。
        args_prefix: Vec<String>,
    },
}

impl PolicySubject {
    fn matches(&self, input: &PolicyInput) -> bool {
        match self {
            Self::AnyTool => true,
            Self::Tool(name) => input.tool_name == *name,
            Self::ToolPathPrefix { tool, prefix } => {
                input.tool_name == *tool
                    && input
                        .arguments
                        .get("path")
                        .and_then(Value::as_str)
                        .is_some_and(|path| path.starts_with(prefix.as_str()))
            }
            Self::CommandPrefix {
                program,
                args_prefix,
            } => {
                if input.tool_name != tools::RUN_COMMAND {
                    return false;
                }
                let actual_program = input
                    .arguments
                    .get("program")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let actual_args: Vec<&str> = input
                    .arguments
                    .get("args")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                actual_program == program
                    && actual_args.len() >= args_prefix.len()
                    && actual_args
                        .iter()
                        .zip(args_prefix.iter())
                        .all(|(actual, expected)| actual == expected)
            }
        }
    }

    fn specificity(&self) -> usize {
        match self {
            Self::AnyTool => 0,
            Self::Tool(_) => 1,
            Self::ToolPathPrefix { prefix, .. } => 2 + prefix.len(),
            Self::CommandPrefix { args_prefix, .. } => 3 + args_prefix.len(),
        }
    }
}

/// 声明式策略规则。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyRule {
    /// 规则唯一标识，用于解释与审计。
    pub id: String,
    /// 作用域约束。
    pub scope: PolicyRuleScope,
    /// 匹配主体。
    pub subject: PolicySubject,
    /// 命中后的处置。
    pub effect: PolicyAction,
    /// 优先级（越大越优先）。
    pub priority: i32,
    /// 命中后的义务。
    pub obligations: PolicyObligations,
    /// 人类可读原因。
    pub reason: String,
}

impl PolicyRule {
    /// 创建工具级规则。
    pub fn tool(
        id: impl Into<String>,
        tool_name: impl Into<String>,
        effect: PolicyAction,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            scope: PolicyRuleScope::default(),
            subject: PolicySubject::Tool(tool_name.into()),
            effect,
            priority: 0,
            obligations: PolicyObligations::default(),
            reason: reason.into(),
        }
    }

    /// 设置作用域。
    pub fn with_scope(mut self, scope: PolicyRuleScope) -> Self {
        self.scope = scope;
        self
    }

    /// 设置优先级。
    pub fn with_priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }

    /// 设置义务。
    pub fn with_obligations(mut self, obligations: PolicyObligations) -> Self {
        self.obligations = obligations;
        self
    }
}

/// 策略评估端口。
pub trait PolicyEvaluator: Send + Sync {
    /// 评估单次工具调用并返回带解释的决策。
    fn evaluate(&self, input: &PolicyInput) -> PolicyDecision;
}

/// 护栏端口：在规则引擎之前执行快速拒绝或升级审批。
pub trait Guardrail: Send + Sync {
    /// 护栏名称。
    fn name(&self) -> &'static str;
    /// 检查输入；返回 `None` 表示不干预。
    fn check(&self, input: &PolicyInput) -> Option<PolicyDecision>;
}

/// 声明式规则评估器。
#[derive(Debug, Clone, Default)]
pub struct RulePolicyEvaluator {
    rules: Vec<PolicyRule>,
}

impl RulePolicyEvaluator {
    /// 使用给定规则创建评估器。
    pub fn new(rules: Vec<PolicyRule>) -> Self {
        Self { rules }
    }

    /// 追加一条规则。
    pub fn add_rule(&mut self, rule: PolicyRule) {
        self.rules.push(rule);
    }

    /// 返回当前规则快照。
    pub fn rules(&self) -> &[PolicyRule] {
        &self.rules
    }
}

impl PolicyEvaluator for RulePolicyEvaluator {
    fn evaluate(&self, input: &PolicyInput) -> PolicyDecision {
        let mut best: Option<(&PolicyRule, (i32, usize, usize))> = None;
        for rule in &self.rules {
            if !rule.scope.matches(&input.scope) || !rule.subject.matches(input) {
                continue;
            }
            let rank = (
                rule.priority,
                rule.subject.specificity(),
                rule.scope.specificity(),
            );
            best = match best {
                None => Some((rule, rank)),
                Some((current_rule, current_rank)) => {
                    if rank > current_rank
                        || (rank == current_rank
                            && rule.effect.severity() > current_rule.effect.severity())
                    {
                        Some((rule, rank))
                    } else {
                        Some((current_rule, current_rank))
                    }
                }
            };
        }
        match best {
            Some((rule, _)) => PolicyDecision {
                action: rule.effect,
                reason: rule.reason.clone(),
                matched_rule: Some(rule.id.clone()),
                obligations: rule.obligations.clone(),
            },
            None => default_risk_decision(input.risk),
        }
    }
}

fn default_risk_decision(risk: ApprovalRisk) -> PolicyDecision {
    match risk {
        ApprovalRisk::Low => PolicyDecision::allow("默认策略：低风险工具允许执行"),
        ApprovalRisk::Medium => PolicyDecision::ask("默认策略：中风险工具需要审批"),
        ApprovalRisk::High => PolicyDecision::ask("默认策略：高风险工具需要审批"),
    }
}

/// 路径越界护栏：拒绝 `..` 逃逸与绝对路径越出工作区。
#[derive(Debug, Default, Clone, Copy)]
pub struct PathEscapeGuardrail;

impl Guardrail for PathEscapeGuardrail {
    fn name(&self) -> &'static str {
        "path_escape"
    }

    fn check(&self, input: &PolicyInput) -> Option<PolicyDecision> {
        let raw = input.arguments.get("path").and_then(Value::as_str)?;
        let path = Path::new(raw);
        if path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
        {
            return Some(PolicyDecision::deny("路径包含 .. 越界组件，已由护栏拒绝"));
        }
        if path.is_absolute() && !path.starts_with(&input.cwd) {
            return Some(PolicyDecision::deny("绝对路径超出会话工作区，已由护栏拒绝"));
        }
        None
    }
}

/// 危险命令护栏：拒绝已知破坏性命令与危险 shell 调用。
#[derive(Debug, Default, Clone, Copy)]
pub struct DangerousCommandGuardrail;

impl Guardrail for DangerousCommandGuardrail {
    fn name(&self) -> &'static str {
        "dangerous_command"
    }

    fn check(&self, input: &PolicyInput) -> Option<PolicyDecision> {
        if input.tool_name != tools::RUN_COMMAND {
            return None;
        }
        let program = input
            .arguments
            .get("program")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let args: Vec<String> = input
            .arguments
            .get("args")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_ascii_lowercase)
                    .collect()
            })
            .unwrap_or_default();
        if DENY_PROGRAMS.iter().any(|blocked| *blocked == program) {
            return Some(PolicyDecision::deny(format!(
                "程序 {program} 属于高破坏性命令，策略禁止执行"
            )));
        }
        if program == "rm"
            && args.iter().any(|arg| arg == "-rf" || arg == "-fr")
            && args.iter().any(|arg| arg == "/" || arg == "/*")
        {
            return Some(PolicyDecision::deny("禁止递归删除根目录"));
        }
        if SHELL_PROGRAMS.contains(&program.as_str()) {
            let joined = args.join(" ");
            if DANGEROUS_SHELL_TOKENS
                .iter()
                .any(|marker| joined.contains(marker))
            {
                return Some(PolicyDecision::deny("shell 命令包含危险删除/格式化操作"));
            }
        }
        None
    }
}

/// 策略管道：先执行护栏，再合并多个评估器，遵循最严格决策。
pub struct PolicyPipeline {
    evaluators: Vec<Arc<dyn PolicyEvaluator>>,
    guardrails: Vec<Arc<dyn Guardrail>>,
}

impl PolicyPipeline {
    /// 创建空管道。
    pub fn new() -> Self {
        Self {
            evaluators: Vec::new(),
            guardrails: Vec::new(),
        }
    }

    /// 使用评估器与内置护栏创建管道。
    pub fn builtin(evaluator: Arc<dyn PolicyEvaluator>) -> Self {
        Self {
            evaluators: vec![evaluator],
            guardrails: vec![
                Arc::new(PathEscapeGuardrail),
                Arc::new(DangerousCommandGuardrail),
            ],
        }
    }

    /// 追加评估器。
    pub fn with_evaluator(mut self, evaluator: Arc<dyn PolicyEvaluator>) -> Self {
        self.evaluators.push(evaluator);
        self
    }

    /// 追加护栏。
    pub fn with_guardrail(mut self, guardrail: Arc<dyn Guardrail>) -> Self {
        self.guardrails.push(guardrail);
        self
    }

    /// 返回已注册护栏名称，用于诊断。
    pub fn guardrail_names(&self) -> Vec<&'static str> {
        self.guardrails
            .iter()
            .map(|guardrail| guardrail.name())
            .collect()
    }
}

impl Default for PolicyPipeline {
    fn default() -> Self {
        Self::new()
    }
}

impl PolicyEvaluator for PolicyPipeline {
    fn evaluate(&self, input: &PolicyInput) -> PolicyDecision {
        let mut strictest: Option<PolicyDecision> = None;
        for guardrail in &self.guardrails {
            if let Some(decision) = guardrail.check(input) {
                if decision.action == PolicyAction::Deny {
                    return decision;
                }
                if strictest
                    .as_ref()
                    .is_none_or(|current| decision.action.severity() > current.action.severity())
                {
                    strictest = Some(decision);
                }
            }
        }
        for evaluator in &self.evaluators {
            let decision = evaluator.evaluate(input);
            if decision.action == PolicyAction::Deny {
                return decision;
            }
            if strictest
                .as_ref()
                .is_none_or(|current| decision.action.severity() > current.action.severity())
            {
                strictest = Some(decision);
            }
        }
        strictest.unwrap_or_else(|| PolicyDecision::ask("默认策略：未命中任何规则，拒绝自动执行"))
    }
}

/// 兼容旧调用的规则引擎封装；内部委托 [`RulePolicyEvaluator`]。
#[derive(Debug, Clone, Default)]
pub struct PolicyEngine {
    evaluator: RulePolicyEvaluator,
}

impl PolicyEngine {
    /// 创建 code 模式默认策略。
    ///
    /// 只读工具默认放行；写入、删除、移动与命令执行默认进入审批；
    /// 未知工具按风险等级回退，高风险不会静默放行。
    pub fn default_code() -> Self {
        let mut rules = Vec::new();
        for (index, tool) in [
            tools::READ_FILE,
            tools::LIST_DIR,
            tools::GLOB,
            tools::GREP,
            tools::TODO_WRITE,
        ]
        .into_iter()
        .enumerate()
        {
            rules.push(PolicyRule::tool(
                format!("default:allow:{index}:{tool}"),
                tool,
                PolicyAction::Allow,
                format!("只读工具 {tool} 默认放行"),
            ));
        }
        for (index, tool) in [
            tools::WRITE_FILE,
            tools::EDIT_FILE,
            tools::DELETE_FILE,
            tools::MOVE_FILE,
            tools::RUN_COMMAND,
        ]
        .into_iter()
        .enumerate()
        {
            rules.push(PolicyRule::tool(
                format!("default:ask:{index}:{tool}"),
                tool,
                PolicyAction::Ask,
                format!("变更型工具 {tool} 需要人工审批"),
            ));
        }
        Self {
            evaluator: RulePolicyEvaluator::new(rules),
        }
    }

    /// 添加或覆盖单个工具的规则（更高优先级）。
    pub fn with_rule(self, tool_name: impl Into<String>, action: PolicyAction) -> Self {
        let tool_name = tool_name.into();
        let mut evaluator = self.evaluator;
        evaluator.add_rule(
            PolicyRule::tool(
                format!("custom:{}", tool_name),
                tool_name.clone(),
                action,
                format!("自定义规则覆盖工具 {tool_name}"),
            )
            .with_priority(10),
        );
        Self { evaluator }
    }

    /// 兼容旧接口：仅按工具名/风险返回动作。
    pub fn decide(&self, tool_name: &str, risk: ApprovalRisk) -> PolicyAction {
        self.evaluator
            .evaluate(&PolicyInput::simple(tool_name, risk))
            .action
    }
}

impl PolicyEvaluator for PolicyEngine {
    fn evaluate(&self, input: &PolicyInput) -> PolicyDecision {
        self.evaluator.evaluate(input)
    }
}

/// 将审批风险转换为稳定文本。
pub fn risk_label(risk: ApprovalRisk) -> &'static str {
    match risk {
        ApprovalRisk::Low => RISK_LOW,
        ApprovalRisk::Medium => RISK_MEDIUM,
        ApprovalRisk::High => RISK_HIGH,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use oc_protocol::{ApprovalRisk, tools};
    use serde_json::json;

    use super::{
        PolicyAction, PolicyEngine, PolicyEvaluator, PolicyInput, PolicyObligations,
        PolicyPipeline, PolicyRule, PolicyRuleScope, PolicyScope, PolicySubject,
        RulePolicyEvaluator,
    };
    use crate::harness::execution::ExecutionEnvironmentKind;

    #[test]
    fn default_code_policy_allows_reads_and_asks_for_mutations() {
        let engine = PolicyEngine::default_code();
        assert_eq!(
            engine.decide(tools::READ_FILE, ApprovalRisk::Low),
            PolicyAction::Allow
        );
        assert_eq!(
            engine.decide(tools::WRITE_FILE, ApprovalRisk::Medium),
            PolicyAction::Ask
        );
        assert_eq!(
            engine.decide(tools::RUN_COMMAND, ApprovalRisk::High),
            PolicyAction::Ask
        );
        assert_eq!(
            engine.decide("unknown_high_risk", ApprovalRisk::High),
            PolicyAction::Ask
        );
    }

    #[test]
    fn explicit_rule_overrides_default_risk_fallback() {
        let engine = PolicyEngine::default_code().with_rule(tools::RUN_COMMAND, PolicyAction::Deny);
        assert_eq!(
            engine.decide(tools::RUN_COMMAND, ApprovalRisk::High),
            PolicyAction::Deny
        );
    }

    #[test]
    fn scoped_and_prefix_rules_choose_most_specific_and_explain_match() {
        let mut rules = vec![
            PolicyRule::tool(
                "allow-write",
                tools::WRITE_FILE,
                PolicyAction::Allow,
                "全局允许写文件",
            ),
            PolicyRule {
                id: "deny-secrets".to_owned(),
                scope: PolicyRuleScope {
                    project_id: Some("p1".to_owned()),
                    ..PolicyRuleScope::default()
                },
                subject: PolicySubject::ToolPathPrefix {
                    tool: tools::WRITE_FILE.to_owned(),
                    prefix: ".env".to_owned(),
                },
                effect: PolicyAction::Deny,
                priority: 1,
                obligations: PolicyObligations::default(),
                reason: "禁止写入环境变量文件".to_owned(),
            },
        ];
        let evaluator = RulePolicyEvaluator::new(std::mem::take(&mut rules));
        let decision = evaluator.evaluate(&PolicyInput::new(
            tools::WRITE_FILE,
            ApprovalRisk::Medium,
            json!({"path": ".env.local", "content": "x"}),
            PathBuf::from("."),
            PolicyScope {
                project_id: Some("p1".to_owned()),
                ..PolicyScope::default()
            },
        ));
        assert_eq!(decision.action, PolicyAction::Deny);
        assert_eq!(decision.matched_rule.as_deref(), Some("deny-secrets"));
        assert!(decision.reason.contains("禁止写入"));
    }

    #[test]
    fn pipeline_guardrails_and_obligations_are_applied() {
        let rules = Arc::new(RulePolicyEvaluator::new(vec![
            PolicyRule::tool(
                "ask-command",
                tools::RUN_COMMAND,
                PolicyAction::Ask,
                "命令需要审批",
            )
            .with_obligations(PolicyObligations {
                minimum_environment: Some(ExecutionEnvironmentKind::Sandboxed),
                single_use_approval: true,
                approval_ttl_ms: Some(60_000),
            }),
        ]));
        let pipeline = PolicyPipeline::builtin(rules);
        let allowed = pipeline.evaluate(&PolicyInput::new(
            tools::RUN_COMMAND,
            ApprovalRisk::High,
            json!({"program": "rustc", "args": ["--version"]}),
            PathBuf::from("."),
            PolicyScope::default(),
        ));
        assert_eq!(allowed.action, PolicyAction::Ask);
        assert_eq!(
            allowed.obligations.minimum_environment,
            Some(ExecutionEnvironmentKind::Sandboxed)
        );

        let denied = pipeline.evaluate(&PolicyInput::new(
            tools::WRITE_FILE,
            ApprovalRisk::Medium,
            json!({"path": "../escape.txt", "content": "x"}),
            PathBuf::from("."),
            PolicyScope::default(),
        ));
        assert_eq!(denied.action, PolicyAction::Deny);
        assert!(denied.reason.contains("越界"));

        let dangerous = pipeline.evaluate(&PolicyInput::new(
            tools::RUN_COMMAND,
            ApprovalRisk::High,
            json!({"program": "format", "args": ["C:"]}),
            PathBuf::from("."),
            PolicyScope::default(),
        ));
        assert_eq!(dangerous.action, PolicyAction::Deny);
        assert!(pipeline.guardrail_names().contains(&"dangerous_command"));
    }
}
