//! 旧工具结果裁剪白盒测试：保留最近条目、阈值与关闭开关。

use oc_protocol::{MessageNode, MessageRole};

use crate::harness::context::prune_tool_results;

fn message(id: &str, role: MessageRole, content: &str) -> MessageNode {
    MessageNode {
        id: id.to_owned(),
        session_id: "session".to_owned(),
        parent_id: None,
        role,
        content: content.to_owned(),
        attachments: Vec::new(),
        reasoning: Vec::new(),
        tool_calls: Vec::new(),
        tool_call_id: (role == MessageRole::Tool).then(|| format!("call-{id}")),
        created_at_ms: 0,
    }
}

#[test]
fn prunes_old_large_tool_results_but_keeps_recent_and_small() {
    let big = "x".repeat(200);
    let mut messages = vec![
        message("u1", MessageRole::User, "任务"),
        message("t1", MessageRole::Tool, &big),
        message("t2", MessageRole::Tool, "small"),
        message("t3", MessageRole::Tool, &big),
        message("t4", MessageRole::Tool, &big),
        message("t5", MessageRole::Tool, &big),
    ];
    let pruned = prune_tool_results(&mut messages, 2, 100);
    assert_eq!(pruned, 2, "只裁剪 t1 与 t3，保留最近 2 条");
    assert!(messages[1].content.contains("较早的工具结果已裁剪"));
    assert_eq!(messages[2].content, "small");
    assert!(messages[3].content.contains("较早的工具结果已裁剪"));
    assert_eq!(messages[4].content, big);
    assert_eq!(messages[5].content, big);
    assert_eq!(messages[5].tool_call_id.as_deref(), Some("call-t5"));
}

#[test]
fn zero_prune_chars_disables_pruning() {
    let mut messages = vec![message("t1", MessageRole::Tool, &"x".repeat(500))];
    assert_eq!(prune_tool_results(&mut messages, 0, 0), 0);
    assert_eq!(messages[0].content.len(), 500);
}
