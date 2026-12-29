//! 模型目录查询 RPC DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 模型能力声明。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ModelCapabilitiesDto {
    /// 上下文窗口 token 上限。
    pub context_window: u64,
    /// 单次最大输出 token 数。
    pub max_output_tokens: u64,
    /// 是否支持工具调用。
    pub supports_tools: bool,
    /// 是否支持流式输出。
    pub supports_streaming: bool,
    /// 是否支持推理内容。
    pub supports_reasoning: bool,
    /// 是否支持视觉输入。
    pub supports_vision: bool,
    /// 是否支持 JSON Schema 结构化输出。
    pub supports_json_schema: bool,
    /// 是否支持提示词缓存。
    pub supports_prompt_cache: bool,
}

/// 模型目录条目。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ModelDescriptorDto {
    /// 模型标识。
    pub id: String,
    /// 别名列表。
    pub aliases: Vec<String>,
    /// 推荐协议。
    pub provider: String,
    /// 能力声明。
    pub capabilities: ModelCapabilitiesDto,
    /// 输入价格（美元/百万 token）。
    pub input_cost_per_million: f64,
    /// 输出价格（美元/百万 token）。
    pub output_cost_per_million: f64,
    /// 缓存读取价格（美元/百万 token）。
    pub cache_read_cost_per_million: f64,
    /// 缓存写入价格（美元/百万 token）。
    pub cache_write_cost_per_million: f64,
}

/// `model.list` 请求参数。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ModelListParams {
    /// 是否从 Provider `/models` 端点刷新远端模型列表。
    #[serde(default)]
    pub refresh: bool,
}

/// `model.list` 返回结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ModelListResult {
    /// 模型列表（内置 + 配置覆盖 + 远端刷新）。
    pub models: Vec<ModelDescriptorDto>,
}
