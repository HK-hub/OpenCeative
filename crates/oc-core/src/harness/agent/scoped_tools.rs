//! 工具白名单视图：按 Agent 定义的 `allowed_tools` 过滤注册表。

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::harness::provider::ToolDefinition;
use crate::harness::tools::{Tool, ToolRegistry, ToolSpec};

/// 带白名单过滤的工具注册表视图。
pub struct ScopedToolRegistry {
    inner: Arc<dyn ToolRegistry>,
    allowed: Option<BTreeSet<String>>,
}

impl ScopedToolRegistry {
    /// 以白名单包裹底层注册表；`allowed` 为 `None` 表示不过滤。
    pub fn new(inner: Arc<dyn ToolRegistry>, allowed: Option<Vec<String>>) -> Self {
        Self {
            inner,
            allowed: allowed.map(|names| names.into_iter().collect()),
        }
    }

    fn allows(&self, name: &str) -> bool {
        self.allowed
            .as_ref()
            .is_none_or(|allowed| allowed.contains(name))
    }
}

impl ToolRegistry for ScopedToolRegistry {
    fn register(&self, tool: Arc<dyn Tool>) {
        self.inner.register(tool);
    }

    fn unregister(&self, name: &str) -> bool {
        if self.allows(name) {
            self.inner.unregister(name)
        } else {
            false
        }
    }

    fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.allows(name).then(|| self.inner.get(name)).flatten()
    }

    fn definitions(&self) -> Vec<ToolDefinition> {
        self.inner
            .definitions()
            .into_iter()
            .filter(|definition| self.allows(&definition.name))
            .collect()
    }

    fn specs(&self) -> Vec<ToolSpec> {
        self.inner
            .specs()
            .into_iter()
            .filter(|spec| self.allows(&spec.name))
            .collect()
    }

    fn names(&self) -> Vec<String> {
        self.inner
            .names()
            .into_iter()
            .filter(|name| self.allows(name))
            .collect()
    }
}
