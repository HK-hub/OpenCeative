//! 上下文组装测试：片段排序、压缩投影与 token 估算一致性。

use std::sync::Arc;

use oc_core::harness::context::{
    ContextAssembler, ContextFragmentProvider, ContextRequest, DefaultContextAssembler,
    TiktokenTokenEstimator,
};
use oc_core::harness::provider::ChatMessage;
use oc_protocol::{Compaction, MessageNode, MessageRole};

fn message(id: &str, role: MessageRole, content: &str) -> MessageNode {
    MessageNode {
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
    };
    let estimator: Arc<dyn oc_core::harness::context::TokenEstimator> =
        Arc::new(TiktokenTokenEstimator::new());
    let assembler =
        DefaultContextAssembler::builtin(estimator).with_provider(Arc::new(SuffixFragment));
    let projection = assembler.assemble(&request);
    assert_eq!(projection.messages.len(), 4);
    assert!(matches!(
        &projection.messages[0],
        ChatMessage { content: Some(content), .. } if content == "系统"
    ));
    assert!(
        projection.messages[1]
            .content
            .as_deref()
            .is_some_and(|content| content.contains("旧摘要"))
    );
    assert_eq!(projection.messages[2].content.as_deref(), Some("新问题"));
    assert_eq!(projection.messages[3].content.as_deref(), Some("尾片段"));
    assert!(projection.estimated_tokens > 0);
    assert_eq!(projection.estimated_tokens, assembler.estimate(&request));
}
