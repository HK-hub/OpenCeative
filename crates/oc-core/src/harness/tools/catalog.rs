//! 工具目录、暴露策略与注册表适配器。
//!
//! `ToolCatalog` 是发现工具与上下文过滤共同依赖的端口；`ToolExposurePolicy`
//! 把配置的延迟/强制加载 glob 与工具自身的 [`ToolExposure`] 组合成最终延迟判定。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use globset::{Glob, GlobSet, GlobSetBuilder};

use crate::harness::mcp::{MCP_TOOL_NAME_SEPARATOR, MCP_TOOL_PREFIX};
use crate::harness::provider::ToolDefinition;

use super::activation::ToolActivation;
use super::contract::{Tool, ToolRegistry};
use super::tool_search::ToolSearchSettings;

/// 工具对模型的暴露方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolExposure {
    /// 每次模型请求直接暴露完整定义。
    #[default]
    Eager,
    /// 默认隐藏，经 `tool_search` 激活或直接调用后暴露。
    Deferred,
}

/// 工具来源；用于结果展示与后续按来源过滤。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolSource {
    /// 内置工具。
    Builtin,
    /// MCP 服务器提供的工具。
    Mcp {
        /// MCP 服务器名称。
        server: String,
    },
    /// 插件提供的工具。
    Plugin {
        /// 插件名称。
        name: String,
    },
}

/// 注册表快照条目。
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCatalogEntry {
    /// 暴露给模型的完整声明。
    pub definition: ToolDefinition,
    /// 工具自身声明的暴露方式。
    pub exposure: ToolExposure,
    /// 可选检索关键词（来自 `Tool::search_hint`）。
    pub search_hint: Option<String>,
    /// 工具来源。
    pub source: ToolSource,
}

/// 工具目录端口；实现必须无 IO 或仅读取内存快照，并保证名称排序稳定。
pub trait ToolCatalog: Send + Sync {
    /// 返回当前已注册工具的快照（按名称排序）。
    fn entries(&self) -> Vec<ToolCatalogEntry>;
}

/// 步骤级固定的工具实例；执行阶段绑定该实例，避免注册表在步骤中途变化。
#[derive(Clone)]
pub struct PinnedTool {
    tool: Arc<dyn Tool>,
}

impl PinnedTool {
    /// 包装一个工具实例。
    pub fn new(tool: Arc<dyn Tool>) -> Self {
        Self { tool }
    }

    /// 返回工具名。
    pub fn name(&self) -> &str {
        self.tool.name()
    }

    /// 返回底层工具句柄。
    pub fn tool(&self) -> Arc<dyn Tool> {
        Arc::clone(&self.tool)
    }
}

impl fmt::Debug for PinnedTool {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("PinnedTool")
            .field(&self.tool.name())
            .finish()
    }
}

/// 单个模型步捕获的工具快照：目录条目与实际执行实例来自同一次注册表读取。
#[derive(Debug, Clone, Default)]
pub struct StepToolCatalog {
    entries: Vec<ToolCatalogEntry>,
    tools: BTreeMap<String, PinnedTool>,
}

impl StepToolCatalog {
    /// 从注册表捕获全部可见/延迟工具条目与实例。
    pub fn capture(registry: &dyn ToolRegistry) -> Self {
        let mut entries = Vec::new();
        let mut tools = BTreeMap::new();
        for tool in registry.snapshot() {
            let name = tool.name().to_owned();
            entries.push(ToolCatalogEntry {
                definition: ToolDefinition {
                    name: name.clone(),
                    description: tool.description().to_owned(),
                    parameters: tool.parameters_schema(),
                },
                exposure: tool.exposure(),
                search_hint: tool.search_hint().map(str::to_owned),
                source: tool_source(&name),
            });
            tools.insert(name, PinnedTool::new(tool));
        }
        entries.sort_by(|left, right| left.definition.name.cmp(&right.definition.name));
        Self { entries, tools }
    }

    /// 按谓词过滤快照（白名单/配置禁用/子代理限制）。
    pub fn filter(mut self, predicate: impl Fn(&ToolCatalogEntry) -> bool) -> Self {
        self.entries.retain(|entry| predicate(entry));
        let names: BTreeSet<&str> = self
            .entries
            .iter()
            .map(|entry| entry.definition.name.as_str())
            .collect();
        self.tools.retain(|name, _| names.contains(name.as_str()));
        self
    }

    /// 返回快照内的工具目录条目（按名称排序）。
    pub fn entries(&self) -> &[ToolCatalogEntry] {
        &self.entries
    }

    /// 按名称取回固定工具实例。
    pub fn get(&self, name: &str) -> Option<PinnedTool> {
        self.tools.get(name).cloned()
    }
}

/// 基于 `ToolRegistry` 的目录适配器。
pub struct RegistryToolCatalog {
    registry: Arc<dyn ToolRegistry>,
}

impl RegistryToolCatalog {
    /// 包装工具注册表端口。
    pub fn new(registry: Arc<dyn ToolRegistry>) -> Self {
        Self { registry }
    }
}

impl ToolCatalog for RegistryToolCatalog {
    fn entries(&self) -> Vec<ToolCatalogEntry> {
        self.registry
            .names()
            .into_iter()
            .filter_map(|name| {
                let tool = self.registry.get(&name)?;
                Some(ToolCatalogEntry {
                    definition: ToolDefinition {
                        name: tool.name().to_owned(),
                        description: tool.description().to_owned(),
                        parameters: tool.parameters_schema(),
                    },
                    exposure: tool.exposure(),
                    search_hint: tool.search_hint().map(str::to_owned),
                    source: tool_source(&name),
                })
            })
            .collect()
    }
}

/// 延迟工具可见性策略。
#[derive(Debug, Clone)]
pub struct ToolExposurePolicy {
    enabled: bool,
    deferred: GlobSet,
    always_load: GlobSet,
}

impl ToolExposurePolicy {
    /// 从配置构建策略；配置阶段已校验，仍返回可诊断错误供防御式处理。
    pub fn from_settings(settings: &ToolSearchSettings) -> Result<Self, globset::Error> {
        Ok(Self {
            enabled: settings.enabled,
            deferred: compile_globs(&settings.deferred_tools)?,
            always_load: compile_globs(&settings.always_load_tools)?,
        })
    }

    /// 判断工具是否应延迟：`tool_search` 永不延迟；`always_load` 优先于 deferred。
    pub fn is_deferred(&self, entry: &ToolCatalogEntry) -> bool {
        if !self.enabled || entry.definition.name == oc_protocol::tools::TOOL_SEARCH {
            return false;
        }
        if self.always_load.is_match(&entry.definition.name) {
            return false;
        }
        entry.exposure == ToolExposure::Deferred || self.deferred.is_match(&entry.definition.name)
    }
}

/// 按允许列表过滤目录条目；`None` 表示不限制。
pub fn filter_allowed_entries(
    entries: Vec<ToolCatalogEntry>,
    allowed: Option<&BTreeSet<String>>,
) -> Vec<ToolCatalogEntry> {
    match allowed {
        Some(allowed) => entries
            .into_iter()
            .filter(|entry| allowed.contains(&entry.definition.name))
            .collect(),
        None => entries,
    }
}

/// 选出当前模型可见工具，并返回尚未加载的延迟工具数量。
pub fn select_visible_tools(
    entries: Vec<ToolCatalogEntry>,
    policy: &ToolExposurePolicy,
    activation: &dyn ToolActivation,
) -> (Vec<ToolDefinition>, usize) {
    let mut visible = Vec::new();
    let mut deferred_count = 0usize;
    for entry in entries {
        if policy.is_deferred(&entry) && !activation.is_active(&entry.definition.name) {
            deferred_count = deferred_count.saturating_add(1);
        } else {
            visible.push(entry.definition);
        }
    }
    (visible, deferred_count)
}

fn compile_globs(patterns: &[String]) -> Result<GlobSet, globset::Error> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        builder.add(Glob::new(pattern)?);
    }
    builder.build()
}

fn tool_source(name: &str) -> ToolSource {
    if let Some(rest) = name.strip_prefix(MCP_TOOL_PREFIX)
        && let Some((server, _tool)) = rest.split_once(MCP_TOOL_NAME_SEPARATOR)
    {
        return ToolSource::Mcp {
            server: server.to_owned(),
        };
    }
    ToolSource::Builtin
}
