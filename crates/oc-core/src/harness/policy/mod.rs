//! 策略评估组件：声明式规则、作用域匹配、护栏与责任链管道。
//!
//! 规则支持按工具名、路径前缀与命令前缀匹配，可按 project/mode/
//! agent_profile/session 作用域覆盖；冲突时遵循“显式 deny 优先、更具体
//! 规则优先、同级取更严格”，并返回命中规则与义务供 UI/审计解释。

mod defaults;
mod guardrails;
mod permission;
mod pipeline;
mod ports;
mod risk;
mod rule_writer;
mod rules;
mod scope;
mod settings;
mod subject;
mod types;

pub use defaults::default_code_rules;
pub use guardrails::{DangerousCommandGuardrail, PathEscapeGuardrail};
pub use permission::PermissionPolicyEvaluator;
pub use pipeline::PolicyPipeline;
pub use ports::{Guardrail, PolicyEvaluator};
pub use risk::risk_label;
pub use rule_writer::{
    ApprovalRuleWriteRequest, ConfigPermissionRuleWriter, PermissionRuleWriteError,
    PermissionRuleWriteFuture, PermissionRuleWriter,
};
pub use rules::{PolicyRule, RulePolicyEvaluator, default_risk_decision};
pub use scope::PolicyRuleScope;
pub use settings::{
    MAX_PERMISSION_REASON_CHARS, MAX_PERMISSION_RULE_PRIORITY, MAX_PERMISSION_RULES,
    PermissionMode, PermissionRuleConfig, PermissionScopeConfig, PermissionSettings,
    PermissionSettingsError, PermissionSubjectConfig,
};
pub use subject::PolicySubject;
pub use types::{PolicyAction, PolicyDecision, PolicyInput, PolicyObligations, PolicyScope};
