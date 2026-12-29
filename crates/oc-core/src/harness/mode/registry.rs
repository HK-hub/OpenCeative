//! 模式能力包注册表。

use std::collections::BTreeMap;

use oc_protocol::ModeCapabilityPack;

use super::builtin::builtin_modes;
use super::types::ModeCapability;

/// 模式能力包注册表：内置四模式，可被插件或测试追加。
#[derive(Debug, Clone, Default)]
pub struct ModeRegistry {
    modes: BTreeMap<String, ModeCapability>,
}

impl ModeRegistry {
    /// 创建内置 code/work/design/team 注册表。
    pub fn builtin() -> Self {
        let mut registry = Self::default();
        for mode in builtin_modes() {
            registry.register(mode);
        }
        registry
    }

    /// 注册或替换模式能力包。
    pub fn register(&mut self, mode: ModeCapability) {
        self.modes.insert(mode.id.clone(), mode);
    }

    /// 按稳定标识读取模式。
    pub fn get(&self, id: &str) -> Option<&ModeCapability> {
        self.modes.get(id)
    }

    /// 按标识排序列出全部模式。
    pub fn list(&self) -> Vec<&ModeCapability> {
        self.modes.values().collect()
    }

    /// 转换为对外协议能力包列表。
    pub fn packs(&self) -> Vec<ModeCapabilityPack> {
        self.modes.values().map(ModeCapability::to_pack).collect()
    }
}
