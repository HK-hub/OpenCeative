//! 工具调度策略：决定哪些工具可与同批其它调用并发，以及单批并发上限。
//!
//! 默认判断依据是工具的 [`Tool::concurrency_safe`]：默认实现只允许静态只读且
//! 非修改型工具，参数敏感工具可覆写按实际参数判断；未知/非法参数按独占执行。

use serde_json::Value;

use crate::harness::tools::Tool;

/// 工具调度策略端口。
pub trait ToolSchedulingPolicy: Send + Sync {
    /// 单批最多并发执行的工具数量；返回 1 表示完全串行。
    fn max_concurrency(&self) -> usize;
    /// 该工具在给定参数下是否允许与同批其它调用并发执行。
    fn allows_concurrent(&self, tool: &dyn Tool, arguments: &Value) -> bool;
}

/// 默认调度策略：按工具能力声明与配置决定并发。
#[derive(Debug, Clone, Copy)]
pub struct DefaultToolSchedulingPolicy {
    enabled: bool,
    max_concurrency: usize,
}

impl DefaultToolSchedulingPolicy {
    /// 以开关与并发上限创建设置（上限至少为 1）。
    pub fn new(enabled: bool, max_concurrency: usize) -> Self {
        Self {
            enabled,
            max_concurrency: max_concurrency.max(1),
        }
    }
}

impl ToolSchedulingPolicy for DefaultToolSchedulingPolicy {
    fn max_concurrency(&self) -> usize {
        if self.enabled {
            self.max_concurrency
        } else {
            1
        }
    }

    fn allows_concurrent(&self, tool: &dyn Tool, arguments: &Value) -> bool {
        self.enabled && tool.concurrency_safe(arguments)
    }
}

/// 把「是否可并发」序列切成批次：相邻可并发项按上限成批，其余独占一批。
///
/// 例：`[true, true, false, true]` 上限 2 → `[[0,1], [2], [3]]`。
pub fn plan_batches(eligible: &[bool], max_concurrency: usize) -> Vec<Vec<usize>> {
    let limit = max_concurrency.max(1);
    let mut batches: Vec<Vec<usize>> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    for (index, concurrent) in eligible.iter().enumerate() {
        if *concurrent && limit > 1 {
            current.push(index);
            if current.len() == limit {
                batches.push(std::mem::take(&mut current));
            }
            continue;
        }
        if !current.is_empty() {
            batches.push(std::mem::take(&mut current));
        }
        batches.push(vec![index]);
    }
    if !current.is_empty() {
        batches.push(current);
    }
    batches
}
