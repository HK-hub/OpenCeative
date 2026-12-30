//! 默认工具执行器依赖集合。

use std::sync::Arc;

use crate::domain::repositories::{ApprovalRepository, EventRepository};
use crate::harness::approval::ApprovalGateway;
use crate::harness::clock::{Clock, IdGenerator};
use crate::harness::execution::ExecutionEnvironmentResolver;
use crate::harness::hooks::HookRegistry;
use crate::harness::policy::PermissionRuleWriter;
use crate::harness::policy::PolicyEvaluator;
use crate::harness::settings::SettingsProvider;
use crate::harness::telemetry::TelemetrySink;
use crate::harness::terminal::ShellResolver;
use crate::harness::tool_schema::ToolSchemaValidator;
use crate::harness::tools::{ToolCatalog, ToolRegistry};

use super::ports::ToolResultPolicy;

/// 默认工具执行器依赖集合。
pub struct ToolExecutorDeps {
    /// 工具注册表。
    pub tools: Arc<dyn ToolRegistry>,
    /// 工具目录（用于发现工具与延迟策略）。
    pub tool_catalog: Arc<dyn ToolCatalog>,
    /// 策略评估器（通常为 Pipeline）。
    pub policy: Arc<dyn PolicyEvaluator>,
    /// 审批网关。
    pub approvals: Arc<dyn ApprovalGateway>,
    /// 审批记忆规则写入端口。
    pub permission_rules: Arc<dyn PermissionRuleWriter>,
    /// 执行环境解析器。
    pub executions: Arc<ExecutionEnvironmentResolver>,
    /// Schema 校验器。
    pub validator: Arc<dyn ToolSchemaValidator>,
    /// 结果治理策略。
    pub result_policy: Arc<dyn ToolResultPolicy>,
    /// 事件仓储。
    pub events: Arc<dyn EventRepository>,
    /// 审批记录仓储（可选）。
    pub approval_store: Option<Arc<dyn ApprovalRepository>>,
    /// 运行期设置提供者；每次工具执行读取当前快照。
    pub settings: Arc<dyn SettingsProvider>,
    /// 时钟。
    pub clock: Arc<dyn Clock>,
    /// 标识生成器。
    pub ids: Arc<dyn IdGenerator>,
    /// 遥测接收器。
    pub telemetry: Arc<dyn TelemetrySink>,
    /// 终端 shell 解析器。
    pub shell_resolver: Arc<dyn ShellResolver>,
    /// 工具钩子注册表（pre/post 事件）。
    pub hooks: Arc<HookRegistry>,
}
