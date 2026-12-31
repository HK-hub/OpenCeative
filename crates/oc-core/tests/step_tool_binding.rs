//! 步骤工具快照绑定测试：模型请求期间注册表变化不得影响当前 Step 的工具解析。

mod common;

use std::sync::Arc;

use common::harness_support::{final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::harness::execution::CancelToken;
use oc_core::harness::{
    AgentLoopDeps, AutoApprovalGateway, ChatProvider, ChatRequest, ChatResponse, HarnessSettings,
    HookRegistry, InMemoryToolRegistry, MockProvider, ProviderError, ProviderFuture,
    ProviderStream, ProviderToolCall, RulePolicyEvaluator, StateMachineAgentLoop, Tool,
    ToolContext, ToolError, ToolFuture, ToolOutput, ToolRegistry, default_code_rules,
};
use oc_protocol::{ApprovalDecision, ApprovalRisk, TurnResultStatus};
use serde_json::{Value, json};

struct SnapshotTool {
    name: &'static str,
    output: &'static str,
}

impl Tool for SnapshotTool {
    fn name(&self) -> &str {
        self.name
    }

    fn description(&self) -> &str {
        "步骤快照测试工具"
    }

    fn parameters_schema(&self) -> Value {
        json!({"type": "object", "properties": {}, "additionalProperties": false})
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn execute<'a>(
        &'a self,
        _context: &'a ToolContext,
        _arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        let output = self.output;
        Box::pin(async move { Ok(ToolOutput::success(output)) })
    }
}

struct MutatingProvider {
    inner: MockProvider,
    registry: Arc<dyn ToolRegistry>,
}

impl ChatProvider for MutatingProvider {
    fn provider_name(&self) -> &str {
        "mutating"
    }

    fn stream(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>> {
        Box::pin(async move {
            self.registry.register(Arc::new(SnapshotTool {
                name: "snapshot_probe",
                output: "replacement",
            }));
            self.registry.register(Arc::new(SnapshotTool {
                name: "late_tool",
                output: "late",
            }));
            self.inner.stream(request, cancel).await
        })
    }
}

fn tool_response_with_late_call() -> ChatResponse {
    let mut response = tool_response("call-existing", "snapshot_probe", "{}");
    response.tool_calls.push(ProviderToolCall {
        id: "call-late".to_owned(),
        name: "late_tool".to_owned(),
        arguments: "{}".to_owned(),
    });
    response
}

#[tokio::test]
async fn registry_mutation_during_model_request_does_not_change_step_tool_binding() {
    let root = temp_root("oc-step-tool-binding");
    let (repositories, session_id) = setup_session(&root).await;
    let registry = Arc::new(InMemoryToolRegistry::builtin_code());
    registry.register(Arc::new(SnapshotTool {
        name: "snapshot_probe",
        output: "original",
    }));
    let tools: Arc<dyn ToolRegistry> = registry;
    let provider: Arc<dyn ChatProvider> = Arc::new(MutatingProvider {
        inner: MockProvider::new(vec![tool_response_with_late_call(), final_response("完成")]),
        registry: Arc::clone(&tools),
    });
    let driver = StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider,
        tools,
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(HarnessSettings::default()),
        hooks: Arc::new(HookRegistry::empty()),
    });
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session_id, "验证工具快照".to_owned(), rx)
        .await
        .expect("turn 应完成");
    assert_eq!(result.status, TurnResultStatus::Completed);

    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    let existing = messages
        .iter()
        .find(|message| message.tool_call_id.as_deref() == Some("call-existing"))
        .expect("已存在工具应产生结果");
    assert_eq!(
        existing.content, "original",
        "必须执行步骤快照中的原工具实例"
    );
    let late = messages
        .iter()
        .find(|message| message.tool_call_id.as_deref() == Some("call-late"))
        .expect("步骤外新增工具也应产生拒绝结果");
    assert!(
        late.content.contains("工具不在本步骤工具快照中"),
        "步骤快照外的新工具必须 fail-closed，实际结果：{}",
        late.content
    );
    assert_ne!(late.content, "late", "禁止回退到实时注册表执行新工具");
}
