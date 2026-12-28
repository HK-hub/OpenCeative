//! 工具调度白盒测试：分批规则与默认策略的并发判定。

use oc_protocol::ApprovalRisk;

use crate::harness::tool_executor::{
    DefaultToolSchedulingPolicy, ToolSchedulingPolicy, plan_batches,
};
use crate::harness::tools::{ToolCapabilities, ToolSpec};

fn spec(capabilities: ToolCapabilities) -> ToolSpec {
    ToolSpec {
        name: "probe".to_owned(),
        description: "probe".to_owned(),
        parameters: serde_json::json!({"type": "object"}),
        risk: ApprovalRisk::Low,
        capabilities,
    }
}

#[test]
fn plan_batches_groups_adjacent_concurrent_items_up_to_limit() {
    assert_eq!(
        plan_batches(&[true, true, false, true], 2),
        vec![vec![0, 1], vec![2], vec![3]]
    );
    assert_eq!(
        plan_batches(&[true, true, true], 2),
        vec![vec![0, 1], vec![2]]
    );
    assert_eq!(
        plan_batches(&[false, false], 4),
        vec![vec![0], vec![1]],
        "独占项必须单独成批"
    );
}

#[test]
fn plan_batches_serializes_when_limit_is_one() {
    assert_eq!(
        plan_batches(&[true, true, true], 1),
        vec![vec![0], vec![1], vec![2]]
    );
}

#[test]
fn default_policy_only_allows_read_only_non_mutating_tools() {
    let policy = DefaultToolSchedulingPolicy::new(true, 4);
    assert!(policy.allows_concurrent(&spec(ToolCapabilities {
        read_only: true,
        ..ToolCapabilities::default()
    })));
    assert!(!policy.allows_concurrent(&spec(ToolCapabilities {
        read_only: true,
        mutating: true,
        ..ToolCapabilities::default()
    })));
    assert!(!policy.allows_concurrent(&spec(ToolCapabilities {
        mutating: true,
        ..ToolCapabilities::default()
    })));
    assert_eq!(policy.max_concurrency(), 4);
}

#[test]
fn disabled_policy_reports_single_concurrency() {
    let policy = DefaultToolSchedulingPolicy::new(false, 8);
    assert_eq!(policy.max_concurrency(), 1);
    assert!(!policy.allows_concurrent(&spec(ToolCapabilities {
        read_only: true,
        ..ToolCapabilities::default()
    })));
}
