//! 单 turn 延迟工具激活状态。
//!
//! 方案 B 不持久化激活记录：每个 turn 创建独立的内存激活集合，turn 结束即释放，
//! 工具的初始可见范围由所选模式/Agent 画像的白名单与延迟策略决定。

use std::collections::BTreeSet;
use std::fmt;
use std::sync::RwLock;

/// 延迟工具激活端口；作用域由持有者决定（默认实现按 turn 生命周期持有）。
pub trait ToolActivation: Send + Sync {
    /// 幂等激活动延迟工具；空名称与重复名称被忽略。
    fn activate(&self, tool_names: &[String]);
    /// 返回已激活工具名（按名称排序）。
    fn active(&self) -> Vec<String>;
    /// 判断指定工具是否已激活。
    fn is_active(&self, tool_name: &str) -> bool;
}

impl fmt::Debug for dyn ToolActivation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ToolActivation")
    }
}

/// 内存激活集合；由 `LoopState` 每 turn 创建，不跨 turn/进程持久化。
#[derive(Debug, Default)]
pub struct InMemoryToolActivation {
    active: RwLock<BTreeSet<String>>,
}

impl InMemoryToolActivation {
    /// 创建空的 turn 级激活集合。
    pub fn new() -> Self {
        Self::default()
    }
}

impl ToolActivation for InMemoryToolActivation {
    fn activate(&self, tool_names: &[String]) {
        let mut active = self
            .active
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for name in tool_names {
            if !name.trim().is_empty() {
                active.insert(name.clone());
            }
        }
    }

    fn active(&self) -> Vec<String> {
        self.active
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .cloned()
            .collect()
    }

    fn is_active(&self, tool_name: &str) -> bool {
        self.active
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(tool_name)
    }
}
