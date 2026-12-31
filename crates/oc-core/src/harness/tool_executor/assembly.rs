//! 工具执行器统一装配：默认循环、注入循环与作用域循环共用同一构造实现。

use std::sync::Arc;

use crate::config_system::{ConfigService, DefaultConfigValidator};
use crate::domain::repositories::Repositories;
use crate::harness::approval::ApprovalGateway;
use crate::harness::clock::{Clock, IdGenerator};
use crate::harness::execution::ExecutionEnvironmentResolver;
use crate::harness::hooks::HookRegistry;
use crate::harness::policy::{
    ConfigPermissionRuleWriter, PermissionRuleWriter, PolicyEvaluator, PolicyPipeline,
};
use crate::harness::settings::SettingsProvider;
use crate::harness::telemetry::TelemetrySink;
use crate::harness::terminal::SystemShellResolver;
use crate::harness::tool_schema::JsonSchemaValidator;
use crate::harness::tools::{RegistryToolCatalog, ToolRegistry};

use super::deps::ToolExecutorDeps;
use super::executor::DefaultToolExecutor;
use super::ports::ToolExecutor;
use super::result_policy::DefaultToolResultPolicy;

/// 构造统一工具执行器所需的共享端口集合。
pub struct ToolExecutorAssembly<'a> {
    /// 仓储集合。
    pub repositories: &'a Repositories,
    /// 工具注册表。
    pub tools: Arc<dyn ToolRegistry>,
    /// 策略评估器（可已包裹或未包裹，内部幂等处理）。
    pub policy: Arc<dyn PolicyEvaluator>,
    /// 审批网关。
    pub approvals: Arc<dyn ApprovalGateway>,
    /// 运行期设置提供者。
    pub settings: Arc<dyn SettingsProvider>,
    /// 执行环境解析器。
    pub executions: Arc<ExecutionEnvironmentResolver>,
    /// 共享 Hook 注册表。
    pub hooks: Arc<HookRegistry>,
    /// 时钟端口。
    pub clock: Arc<dyn Clock>,
    /// 标识生成器。
    pub ids: Arc<dyn IdGenerator>,
    /// 遥测接收器。
    pub telemetry: Arc<dyn TelemetrySink>,
}

/// 构造统一工具执行器：校验、策略、审批、执行环境、结果治理与遥测全链路。
pub fn assemble_tool_executor(parts: ToolExecutorAssembly<'_>) -> Arc<dyn ToolExecutor> {
    let permission_service = Arc::new(ConfigService::new(
        parts.repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    ));
    let permission_rules: Arc<dyn PermissionRuleWriter> = Arc::new(
        ConfigPermissionRuleWriter::new(parts.repositories.configs.clone(), permission_service),
    );
    let result_policy = Arc::new(DefaultToolResultPolicy::live(
        Arc::clone(&parts.settings),
        Some(parts.repositories.spills.clone()),
    ));
    let policy = PolicyPipeline::ensure_builtin(parts.policy);
    let tool_catalog = Arc::new(RegistryToolCatalog::new(Arc::clone(&parts.tools)));
    Arc::new(DefaultToolExecutor::new(ToolExecutorDeps {
        tools: parts.tools,
        tool_catalog,
        policy,
        approvals: parts.approvals,
        permission_rules,
        executions: parts.executions,
        validator: Arc::new(JsonSchemaValidator),
        result_policy,
        events: parts.repositories.events.clone(),
        approval_store: Some(parts.repositories.approvals.clone()),
        clock: parts.clock,
        ids: parts.ids,
        telemetry: parts.telemetry,
        shell_resolver: Arc::new(SystemShellResolver::default()),
        hooks: parts.hooks,
    }))
}
