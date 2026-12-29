//! 工具故障注入与脚本化工具替身。

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{Value, json};

use oc_core::harness::{Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput};
use oc_protocol::ApprovalRisk;

use crate::injector::{FaultInjector, Trigger};

/// 脚本化工具：返回固定输出并统计执行次数。
pub struct ScriptedTool {
    name: String,
    description: String,
    output: ToolOutput,
    risk: ApprovalRisk,
    calls: AtomicU32,
}

impl ScriptedTool {
    /// 使用名称与固定输出创建脚本化工具（默认低风险、只读）。
    #[must_use]
    pub fn new(name: impl Into<String>, output: ToolOutput) -> Self {
        Self {
            name: name.into(),
            description: "测试用脚本化工具".to_owned(),
            output,
            risk: ApprovalRisk::Low,
            calls: AtomicU32::new(0),
        }
    }

    /// 设置工具风险等级。
    #[must_use]
    pub fn with_risk(mut self, risk: ApprovalRisk) -> Self {
        self.risk = risk;
        self
    }

    /// 返回已执行次数。
    #[must_use]
    pub fn calls(&self) -> u32 {
        self.calls.load(Ordering::SeqCst)
    }
}

impl Tool for ScriptedTool {
    fn name(&self) -> &str {
        &self.name
    }

    fn description(&self) -> &str {
        &self.description
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {},
            "additionalProperties": true
        })
    }

    fn risk(&self) -> ApprovalRisk {
        self.risk
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        _arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            if *context.cancel.borrow() {
                return Err(ToolError::Cancelled);
            }
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(self.output.clone())
        })
    }
}

/// 工具故障脚本。
#[derive(Debug, Clone)]
pub enum ToolFault {
    /// 不执行内部工具，直接返回执行环境错误（模拟进程崩溃/依赖不可用）。
    FailBefore(String),
    /// 先执行内部工具（副作用生效），再返回执行环境错误。
    FailAfter(String),
    /// 不执行内部工具，直接返回指定成功输出（模拟超大输出）。
    ReturnOutput(String),
}

/// 包装任意 [`Tool`] 并按触发规则注入故障。
pub struct FaultInjectingTool {
    inner: Arc<dyn Tool>,
    injector: FaultInjector,
    fault: ToolFault,
}

impl FaultInjectingTool {
    /// 使用内部工具、触发规则与故障脚本创建装饰器。
    #[must_use]
    pub fn new(inner: Arc<dyn Tool>, trigger: Trigger, fault: ToolFault) -> Self {
        Self {
            inner,
            injector: FaultInjector::new(trigger),
            fault,
        }
    }

    /// 返回故障门控（调用与注入计数）。
    #[must_use]
    pub fn injector(&self) -> &FaultInjector {
        &self.injector
    }
}

impl Tool for FaultInjectingTool {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn description(&self) -> &str {
        self.inner.description()
    }

    fn parameters_schema(&self) -> Value {
        self.inner.parameters_schema()
    }

    fn risk(&self) -> ApprovalRisk {
        self.inner.risk()
    }

    fn capabilities(&self) -> ToolCapabilities {
        self.inner.capabilities()
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            if !self.injector.should_inject() {
                return self.inner.execute(context, arguments).await;
            }
            match &self.fault {
                ToolFault::FailBefore(message) => {
                    Err(ToolError::ExecutionEnvironment(message.clone()))
                }
                ToolFault::FailAfter(message) => {
                    let _ = self.inner.execute(context, arguments).await;
                    Err(ToolError::ExecutionEnvironment(message.clone()))
                }
                ToolFault::ReturnOutput(content) => Ok(ToolOutput::success(content.clone())),
            }
        })
    }
}
