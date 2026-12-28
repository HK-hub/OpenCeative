//! 模板注册表：内置模板 + 运行时注册自定义模板。

use std::collections::BTreeMap;
use std::sync::LazyLock;

use super::builtin::builtin_templates;
use super::template::{PromptCategory, PromptTemplate};

/// 默认模板标识。
pub const DEFAULT_PROMPT_TEMPLATE: &str = "code";

/// 系统提示词模板注册表。
#[derive(Debug, Clone, Default)]
pub struct PromptRegistry {
    templates: BTreeMap<String, PromptTemplate>,
}

impl PromptRegistry {
    /// 创建空注册表。
    pub fn new() -> Self {
        Self::default()
    }

    /// 内置注册表：code / design / work / general。
    pub fn builtin() -> Self {
        let mut registry = Self::new();
        for template in builtin_templates() {
            registry.register(template);
        }
        registry
    }

    /// 注册或替换模板。
    pub fn register(&mut self, template: PromptTemplate) {
        self.templates.insert(template.id.clone(), template);
    }

    /// 按标识取模板。
    pub fn get(&self, id: &str) -> Option<&PromptTemplate> {
        self.templates.get(id)
    }

    /// 列出全部模板（按标识排序，结果稳定）。
    pub fn list(&self) -> Vec<&PromptTemplate> {
        self.templates.values().collect()
    }

    /// 列出指定分类的模板。
    pub fn list_by_category(&self, category: PromptCategory) -> Vec<&PromptTemplate> {
        self.templates
            .values()
            .filter(|template| template.category == category)
            .collect()
    }
}

/// 全局内置注册表（只读，避免每次渲染重复构造）。
pub fn builtin_registry() -> &'static PromptRegistry {
    static REGISTRY: LazyLock<PromptRegistry> = LazyLock::new(PromptRegistry::builtin);
    &REGISTRY
}
