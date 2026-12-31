//! 工具调度白盒测试：分批规则、默认策略与参数级并发覆写。

use oc_protocol::ApprovalRisk;
use serde_json::{Value, json};

use crate::harness::tool_executor::{
    DefaultToolSchedulingPolicy, ToolSchedulingPolicy, plan_batches,
};
use crate::harness::tools::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};

struct ProbeTool {
    capabilities: ToolCapabilities,
    override_safe: Option<bool>,
}

impl Tool for ProbeTool {
    fn name(&self) -> &str {
        "probe"
    }

    fn description(&self) -> &str {
        "probe"
    }

    fn parameters_schema(&self) -> Value {
        json!({"type": "object"})
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn capabilities(&self) -> ToolCapabilities {
        self.capabilities
    }

    fn concurrency_safe(&self, _arguments: &Value) -> bool {
        self.override_safe
            .unwrap_or(self.capabilities.read_only && !self.capabilities.mutating)
    }

    fn execute<'a>(
        &'a self,
        _context: &'a ToolContext,
        _arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async { Ok(ToolOutput::success("ok")) })
    }
}

fn probe(capabilities: ToolCapabilities, override_safe: Option<bool>) -> ProbeTool {
    ProbeTool {
        capabilities,
        override_safe,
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
fn default_policy_uses_tool_concurrency_declaration() {
    let policy = DefaultToolSchedulingPolicy::new(true, 4);
    let arguments = json!({});
    let read_only = probe(
        ToolCapabilities {
            read_only: true,
            ..ToolCapabilities::default()
        },
        None,
    );
    assert!(policy.allows_concurrent(&read_only, &arguments));
    let read_mutating = probe(
        ToolCapabilities {
            read_only: true,
            mutating: true,
            ..ToolCapabilities::default()
        },
        None,
    );
    assert!(!policy.allows_concurrent(&read_mutating, &arguments));
    let mutating = probe(
        ToolCapabilities {
            mutating: true,
            ..ToolCapabilities::default()
        },
        None,
    );
    assert!(!policy.allows_concurrent(&mutating, &arguments));
    assert_eq!(policy.max_concurrency(), 4);
}

#[test]
fn tool_can_override_concurrency_for_specific_arguments() {
    let policy = DefaultToolSchedulingPolicy::new(true, 4);
    let command = probe(
        ToolCapabilities {
            mutating: true,
            process: true,
            ..ToolCapabilities::default()
        },
        Some(true),
    );
    assert!(policy.allows_concurrent(&command, &json!({"program": "grep"})));
}

#[test]
fn disabled_policy_reports_single_concurrency() {
    let policy = DefaultToolSchedulingPolicy::new(false, 8);
    let read_only = probe(
        ToolCapabilities {
            read_only: true,
            ..ToolCapabilities::default()
        },
        None,
    );
    assert_eq!(policy.max_concurrency(), 1);
    assert!(!policy.allows_concurrent(&read_only, &json!({})));
}
