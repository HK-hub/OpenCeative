//! 模式能力包的值对象与协议转换。

use oc_protocol::ModeCapabilityPack;

/// 能力包版本；0.x 开发期固定为 `1`。
const MODE_PACK_VERSION: &str = "1";

/// Core 运行时消费的模式能力定义。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModeCapability {
    /// 稳定模式标识。
    pub id: String,
    /// 用途说明。
    pub description: String,
    /// 默认系统提示词模板标识。
    pub prompt_template: String,
    /// 默认 Agent Profile 标识。
    pub default_agent_profile: String,
    /// 工具白名单；`None` 表示不限制。
    pub allowed_tools: Option<Vec<String>>,
    /// 客户端建议使用的 UI surface。
    pub ui_surface: Option<String>,
}

impl ModeCapability {
    /// 转换为对外协议能力包。
    pub fn to_pack(&self) -> ModeCapabilityPack {
        ModeCapabilityPack {
            id: self.id.clone(),
            version: MODE_PACK_VERSION.to_owned(),
            description: self.description.clone(),
            tool_names: self.allowed_tools.clone().unwrap_or_default(),
            ui_surface: self.ui_surface.clone(),
        }
    }
}
