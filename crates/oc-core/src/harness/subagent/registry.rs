//! 子代理类型注册表：内置类型 + 运行时注册自定义类型。

use std::collections::BTreeMap;

use super::profiles::builtin_profiles;
use super::types::{SubagentProfile, SubagentProfileInfo};

/// 子代理类型注册表（按名称排序，结果稳定）。
#[derive(Debug, Clone, Default)]
pub struct SubagentRegistry {
    profiles: BTreeMap<String, SubagentProfile>,
}

impl SubagentRegistry {
    /// 创建空注册表。
    pub fn new() -> Self {
        Self::default()
    }

    /// 内置注册表：`general-purpose` / `explore` / `plan`。
    pub fn builtin() -> Self {
        let mut registry = Self::new();
        for profile in builtin_profiles() {
            registry.register(profile);
        }
        registry
    }

    /// 注册或替换一个子代理类型。
    pub fn register(&mut self, profile: SubagentProfile) {
        self.profiles.insert(profile.name.clone(), profile);
    }

    /// 按名称读取类型定义。
    pub fn get(&self, name: &str) -> Option<&SubagentProfile> {
        self.profiles.get(name)
    }

    /// 列出全部类型摘要（按名称排序）。
    pub fn infos(&self) -> Vec<SubagentProfileInfo> {
        self.profiles
            .values()
            .map(|profile| SubagentProfileInfo {
                name: profile.name.clone(),
                description: profile.description.clone(),
                model: profile.model.clone(),
            })
            .collect()
    }

    /// 列出全部类型名称（按名称排序）。
    pub fn names(&self) -> Vec<String> {
        self.profiles.keys().cloned().collect()
    }
}
