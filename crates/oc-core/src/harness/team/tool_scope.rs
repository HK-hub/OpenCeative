//! teammate 工具注册表视图：按白名单过滤，并把 `task_*` 工具替换为共享任务板版本。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use oc_protocol::tools as tool_names;

use crate::domain::repositories::TaskRepository;
use crate::harness::provider::ToolDefinition;
use crate::harness::tasks::TaskOwner;
use crate::harness::tools::{
    TaskClaimTool, TaskCreateTool, TaskGetTool, TaskListTool, TaskUpdateTool, Tool, ToolRegistry,
    ToolSpec,
};

use super::task_scope::BoardScopedTaskRepository;

/// 带白名单与任务板重定向的 teammate 工具视图。
pub(crate) struct TeamToolRegistry {
    inner: Arc<dyn ToolRegistry>,
    allowed: BTreeSet<String>,
    task_tools: BTreeMap<String, Arc<dyn Tool>>,
}

impl TeamToolRegistry {
    /// 构造 teammate 工具视图；任务工具共享 lead 会话任务板。
    pub(crate) fn for_teammate(
        inner: Arc<dyn ToolRegistry>,
        tasks: Arc<dyn TaskRepository>,
        board_session_id: String,
        actor: TaskOwner,
        allowed: Vec<String>,
    ) -> Self {
        let scoped: Arc<dyn TaskRepository> = Arc::new(BoardScopedTaskRepository::new(
            tasks,
            board_session_id,
            actor,
        ));
        let mut task_tools: BTreeMap<String, Arc<dyn Tool>> = BTreeMap::new();
        task_tools.insert(
            tool_names::TASK_CREATE.to_owned(),
            Arc::new(TaskCreateTool::new(Arc::clone(&scoped))),
        );
        task_tools.insert(
            tool_names::TASK_GET.to_owned(),
            Arc::new(TaskGetTool::new(Arc::clone(&scoped))),
        );
        task_tools.insert(
            tool_names::TASK_UPDATE.to_owned(),
            Arc::new(TaskUpdateTool::new(Arc::clone(&scoped))),
        );
        task_tools.insert(
            tool_names::TASK_LIST.to_owned(),
            Arc::new(TaskListTool::new(Arc::clone(&scoped))),
        );
        task_tools.insert(
            tool_names::TASK_CLAIM.to_owned(),
            Arc::new(TaskClaimTool::new(scoped)),
        );
        Self {
            inner,
            allowed: allowed.into_iter().collect(),
            task_tools,
        }
    }

    fn allows(&self, name: &str) -> bool {
        self.allowed.contains(name)
    }
}

impl ToolRegistry for TeamToolRegistry {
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
        if !self.allows(name) {
            return None;
        }
        self.task_tools
            .get(name)
            .cloned()
            .or_else(|| self.inner.get(name))
    }

    fn definitions(&self) -> Vec<ToolDefinition> {
        let mut definitions: Vec<ToolDefinition> = self
            .inner
            .definitions()
            .into_iter()
            .filter(|definition| self.allows(&definition.name))
            .map(|definition| match self.task_tools.get(&definition.name) {
                Some(tool) => ToolDefinition {
                    name: tool.name().to_owned(),
                    description: tool.description().to_owned(),
                    parameters: tool.parameters_schema(),
                },
                None => definition,
            })
            .collect();
        for (name, tool) in &self.task_tools {
            if self.allows(name) && !definitions.iter().any(|item| &item.name == name) {
                definitions.push(ToolDefinition {
                    name: tool.name().to_owned(),
                    description: tool.description().to_owned(),
                    parameters: tool.parameters_schema(),
                });
            }
        }
        definitions.sort_by(|left, right| left.name.cmp(&right.name));
        definitions
    }

    fn specs(&self) -> Vec<ToolSpec> {
        let mut specs: Vec<ToolSpec> = self
            .inner
            .specs()
            .into_iter()
            .filter(|spec| self.allows(&spec.name))
            .map(|spec| match self.task_tools.get(&spec.name) {
                Some(tool) => tool.spec(),
                None => spec,
            })
            .collect();
        for (name, tool) in &self.task_tools {
            if self.allows(name) && !specs.iter().any(|item| &item.name == name) {
                specs.push(tool.spec());
            }
        }
        specs.sort_by(|left, right| left.name.cmp(&right.name));
        specs
    }

    fn names(&self) -> Vec<String> {
        let mut names: BTreeSet<String> = self
            .inner
            .names()
            .into_iter()
            .filter(|name| self.allows(name))
            .collect();
        for name in self.task_tools.keys() {
            if self.allows(name) {
                names.insert(name.clone());
            }
        }
        names.into_iter().collect()
    }
}
