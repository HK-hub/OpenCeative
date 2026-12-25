//! code 模式的第一方能力包插件。
//!
//! 本插件只声明工具集合与 UI surface，不实现工具执行；工具执行由
//! `oc-core` 的注册表与 driver 负责。工具名称集中在本模块常量中，
//! 避免在测试、策略与 UI 中重复散落字符串。

#![forbid(unsafe_code)]

use oc_plugin_api::{Plugin, PluginError, PluginRegistryBuilder};
use oc_protocol::{ModeCapabilityPack, PluginDescriptor, tools};

const PLUGIN_ID: &str = "oc-plugin-code";
const PLUGIN_DESCRIPTION: &str = "第一方 code 模式能力包";
const CAPABILITY_PACK_ID: &str = "code";
const CAPABILITY_PACK_DESCRIPTION: &str = "本地项目编码工作区";
const UI_SURFACE_CODE_WORKBENCH: &str = "code-workbench";

/// code 模式 v1 暴露的完整内置工具集合。
pub const CODE_TOOLS: [&str; 12] = [
    tools::READ_FILE,
    tools::WRITE_FILE,
    tools::EDIT_FILE,
    tools::DELETE_FILE,
    tools::MOVE_FILE,
    tools::LIST_DIR,
    tools::GLOB,
    tools::GREP,
    tools::RUN_COMMAND,
    tools::WEB_FETCH,
    tools::WEB_SEARCH,
    tools::TODO_WRITE,
];

/// 注册 code 模式能力包的编译期插件。
#[derive(Debug, Default)]
pub struct CodePlugin;

impl Plugin for CodePlugin {
    fn descriptor(&self) -> PluginDescriptor {
        PluginDescriptor {
            id: PLUGIN_ID.to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            description: PLUGIN_DESCRIPTION.to_owned(),
        }
    }

    fn register(&self, builder: &mut PluginRegistryBuilder) -> Result<(), PluginError> {
        builder.register_capability_pack(ModeCapabilityPack {
            id: CAPABILITY_PACK_ID.to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            description: CAPABILITY_PACK_DESCRIPTION.to_owned(),
            tool_names: CODE_TOOLS.iter().map(|name| (*name).to_owned()).collect(),
            ui_surface: Some(UI_SURFACE_CODE_WORKBENCH.to_owned()),
        });
        Ok(())
    }
}
