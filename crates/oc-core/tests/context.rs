//! 上下文组装测试：片段排序、压缩投影与 token 估算一致性。

use std::sync::Arc;

use oc_core::harness::context::{
    ContextAssembler, ContextFragmentProvider, ContextRequest, ConversationFragment,
    DefaultContextAssembler, TiktokenTokenEstimator,
};
use oc_core::harness::provider::{ChatMessage, ChatRole};
use oc_protocol::{Compaction, MessageNode, MessageRole, ToolCallSpec};

fn message(id: &str, role: MessageRole, content: &str) -> MessageNode {
    MessageNode {
        attachments: Vec::new(),
        id: id.to_owned(),
        session_id: "session".to_owned(),
        parent_id: None,
        role,
        content: content.to_owned(),
        reasoning: Vec::new(),
        tool_calls: Vec::new(),
        tool_call_id: None,
        created_at_ms: 0,
    }
}

struct SuffixFragment;

impl ContextFragmentProvider for SuffixFragment {
    fn name(&self) -> &'static str {
        "suffix"
    }
    fn priority(&self) -> i32 {
        99
    }
    fn provide(&self, _request: &ContextRequest<'_>) -> Vec<ChatMessage> {
        vec![ChatMessage::system("尾片段")]
    }
}

#[test]
fn assembler_orders_fragments_and_projects_compaction() {
    let messages = vec![
        message("m1", MessageRole::User, "旧问题"),
        message("m2", MessageRole::Assistant, "旧回答"),
        message("m3", MessageRole::User, "新问题"),
    ];
    let compaction = Compaction {
        summary: "旧摘要".to_owned(),
        first_kept_message_id: Some("m3".to_owned()),
        tokens_before: 10,
        system_snapshot: None,
    };
    let tools = Vec::new();
    let request = ContextRequest {
        system_prompt: "系统",
        messages: &messages,
        compaction: Some(&compaction),
        tools: &tools,
        memory: &[],
        skills: &[],
        omitted_skills: 0,
        project_instructions: None,
        environment: None,
        todos: &[],
        goal: None,
    };
    let estimator: Arc<dyn oc_core::harness::context::TokenEstimator> =
        Arc::new(TiktokenTokenEstimator::new());
    let assembler =
        DefaultContextAssembler::builtin(estimator).with_provider(Arc::new(SuffixFragment));
    let projection = assembler.assemble(&request);
    assert_eq!(projection.messages.len(), 4);
    assert_eq!(projection.messages[0].role, ChatRole::System);
    assert_eq!(projection.messages[0].text().as_deref(), Some("系统"));
    assert!(
        projection.messages[1]
            .text()
            .as_deref()
            .is_some_and(|content| content.contains("旧摘要"))
    );
    assert_eq!(projection.messages[2].text().as_deref(), Some("新问题"));
    assert_eq!(projection.messages[3].text().as_deref(), Some("尾片段"));
    assert!(projection.estimated_tokens > 0);
    assert_eq!(projection.estimated_tokens, assembler.estimate(&request));
}

#[test]
fn conversation_projection_defers_injected_notice_until_after_tool_results() {
    let mut assistant = message("m1", MessageRole::Assistant, "");
    assistant.tool_calls = vec![ToolCallSpec {
        id: "call-1".to_owned(),
        name: "read_file".to_owned(),
        arguments: "{}".to_owned(),
    }];
    let mut tool = message("m3", MessageRole::Tool, "工具结果");
    tool.tool_call_id = Some("call-1".to_owned());
    let messages = vec![
        assistant,
        message("m2", MessageRole::User, "[harness] 后台任务完成通知"),
        tool,
    ];
    let tools = Vec::new();
    let request = ContextRequest {
        system_prompt: "",
        messages: &messages,
        compaction: None,
        tools: &tools,
        memory: &[],
        skills: &[],
        omitted_skills: 0,
        project_instructions: None,
        environment: None,
        todos: &[],
        goal: None,
    };
    let projected = ConversationFragment.provide(&request);
    assert_eq!(projected.len(), 3);
    assert_eq!(projected[0].role, ChatRole::Assistant);
    assert_eq!(projected[1].role, ChatRole::Tool);
    assert_eq!(projected[1].text().as_deref(), Some("工具结果"));
    assert_eq!(projected[2].role, ChatRole::User);
    assert_eq!(
        projected[2].text().as_deref(),
        Some("[harness] 后台任务完成通知")
    );
}
