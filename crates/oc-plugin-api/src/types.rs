//! 插件阶段与钩子声明值对象。

use serde::{Deserialize, Serialize};

/// 第一方插件钩子可挂载的执行阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookStage {
    /// 创建会话前执行。
    BeforeSession,
    /// 每次模型调用前执行。
    BeforeModel,
    /// 工具执行完成后执行。
    AfterTool,
    /// Agent 运行完成前执行。
    BeforeComplete,
}

impl HookStage {
    /// 固定阶段顺序，确保不同阶段的钩子不会相互穿插。
    pub(crate) const ORDERED: [Self; 4] = [
        Self::BeforeSession,
        Self::BeforeModel,
        Self::AfterTool,
        Self::BeforeComplete,
    ];
}

/// 单个钩子的声明与同阶段依赖关系。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookSpec {
    /// 同一阶段内唯一的钩子名称。
    pub name: String,
    /// 钩子所属执行阶段。
    pub stage: HookStage,
    /// 必须先于本钩子执行的同阶段钩子名称。
    #[serde(default)]
    pub after: Vec<String>,
}
