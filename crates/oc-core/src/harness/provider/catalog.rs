//! 模型能力与静态模型目录。
//!
//! Provider 协议适配器不写死模型窗口；运行时通过 [`ModelCatalog`] 解析
//! 模型能力与成本，供上下文预算、压缩与评测消费。

use serde::{Deserialize, Serialize};

use crate::harness::provider::ProviderProtocol;

const DEFAULT_CONTEXT_WINDOW: u64 = 128_000;
const DEFAULT_MAX_OUTPUT: u64 = 16_000;
const ANTHROPIC_CONTEXT_WINDOW: u64 = 200_000;
const ANTHROPIC_MAX_OUTPUT: u64 = 8_192;
const RESPONSES_LARGE_CONTEXT_WINDOW: u64 = 1_047_576;
const RESPONSES_REASONING_CONTEXT_WINDOW: u64 = 200_000;

/// 模型能力声明。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelCapabilities {
    /// 上下文窗口 token 上限。
    pub context_window: u64,
    /// 单次最大输出 token 数。
    pub max_output_tokens: u64,
    /// 是否支持工具调用。
    pub supports_tools: bool,
    /// 是否支持流式输出。
    pub supports_streaming: bool,
    /// 是否支持推理/思考内容。
    pub supports_reasoning: bool,
    /// 是否支持视觉输入。
    pub supports_vision: bool,
    /// 是否支持 JSON Schema 结构化输出。
    pub supports_json_schema: bool,
    /// 是否支持提示词缓存。
    pub supports_prompt_cache: bool,
}

impl Default for ModelCapabilities {
    fn default() -> Self {
        Self {
            context_window: DEFAULT_CONTEXT_WINDOW,
            max_output_tokens: DEFAULT_MAX_OUTPUT,
            supports_tools: true,
            supports_streaming: true,
            supports_reasoning: true,
            supports_vision: true,
            supports_json_schema: true,
            supports_prompt_cache: true,
        }
    }
}

/// 根据模型名称推断保守能力；目录未命中时使用。
pub fn default_capabilities(model: &str) -> ModelCapabilities {
    let lower = model.to_ascii_lowercase();
    let mut capabilities = ModelCapabilities::default();
    if lower.contains("claude") {
        capabilities.context_window = ANTHROPIC_CONTEXT_WINDOW;
        capabilities.max_output_tokens = ANTHROPIC_MAX_OUTPUT;
        capabilities.supports_vision = true;
        capabilities.supports_reasoning = true;
        capabilities.supports_json_schema = false;
        capabilities.supports_prompt_cache = true;
    } else if lower.contains("o1")
        || lower.contains("o3")
        || lower.contains("o4")
        || lower.contains("gpt-5")
    {
        capabilities.supports_reasoning = true;
    }
    capabilities
}

/// 模型目录条目。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelDescriptor {
    /// 模型标识（调用时传入的 model）。
    pub id: String,
    /// 可选别名列表。
    pub aliases: Vec<String>,
    /// 推荐协议。
    pub provider: ProviderProtocol,
    /// 能力声明。
    pub capabilities: ModelCapabilities,
    /// 输入成本（美元 / 百万 token，估算）。
    pub input_cost_per_million: f64,
    /// 输出成本（美元 / 百万 token，估算）。
    pub output_cost_per_million: f64,
}

/// 模型目录错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CatalogError {
    /// 未找到指定模型或别名。
    #[error("模型目录中不存在：{0}")]
    NotFound(String),
}

/// 模型目录端口。
pub trait ModelCatalog: Send + Sync {
    /// 列出全部模型。
    fn list(&self) -> Vec<ModelDescriptor>;
    /// 按模型标识或别名解析。
    fn resolve(&self, alias: &str) -> Result<ModelDescriptor, CatalogError>;
}

/// 静态内置模型目录。
#[derive(Debug, Clone)]
pub struct StaticModelCatalog {
    models: Vec<ModelDescriptor>,
}

impl StaticModelCatalog {
    /// 创建内置目录，覆盖首批协议常用模型。
    pub fn builtin() -> Self {
        Self {
            models: vec![
                ModelDescriptor {
                    id: "gpt-4o-mini".to_owned(),
                    aliases: vec!["default".to_owned()],
                    provider: ProviderProtocol::OpenAiChat,
                    capabilities: ModelCapabilities {
                        context_window: DEFAULT_CONTEXT_WINDOW,
                        max_output_tokens: DEFAULT_MAX_OUTPUT,
                        supports_vision: true,
                        ..ModelCapabilities::default()
                    },
                    input_cost_per_million: 0.15,
                    output_cost_per_million: 0.60,
                },
                ModelDescriptor {
                    id: "gpt-4o".to_owned(),
                    aliases: vec![],
                    provider: ProviderProtocol::OpenAiChat,
                    capabilities: ModelCapabilities {
                        context_window: DEFAULT_CONTEXT_WINDOW,
                        max_output_tokens: DEFAULT_MAX_OUTPUT,
                        supports_vision: true,
                        ..ModelCapabilities::default()
                    },
                    input_cost_per_million: 2.5,
                    output_cost_per_million: 10.0,
                },
                ModelDescriptor {
                    id: "gpt-4.1".to_owned(),
                    aliases: vec![],
                    provider: ProviderProtocol::OpenAiResponses,
                    capabilities: ModelCapabilities {
                        context_window: RESPONSES_LARGE_CONTEXT_WINDOW,
                        max_output_tokens: DEFAULT_MAX_OUTPUT,
                        supports_vision: true,
                        ..ModelCapabilities::default()
                    },
                    input_cost_per_million: 2.0,
                    output_cost_per_million: 8.0,
                },
                ModelDescriptor {
                    id: "o4-mini".to_owned(),
                    aliases: vec![],
                    provider: ProviderProtocol::OpenAiResponses,
                    capabilities: ModelCapabilities {
                        context_window: RESPONSES_REASONING_CONTEXT_WINDOW,
                        max_output_tokens: DEFAULT_MAX_OUTPUT,
                        supports_reasoning: true,
                        supports_vision: true,
                        ..ModelCapabilities::default()
                    },
                    input_cost_per_million: 1.1,
                    output_cost_per_million: 4.4,
                },
                ModelDescriptor {
                    id: "claude-sonnet-4-5".to_owned(),
                    aliases: vec!["claude-sonnet".to_owned()],
                    provider: ProviderProtocol::AnthropicMessages,
                    capabilities: ModelCapabilities {
                        context_window: ANTHROPIC_CONTEXT_WINDOW,
                        max_output_tokens: 64_000,
                        supports_reasoning: true,
                        supports_vision: true,
                        supports_json_schema: false,
                        ..ModelCapabilities::default()
                    },
                    input_cost_per_million: 3.0,
                    output_cost_per_million: 15.0,
                },
                ModelDescriptor {
                    id: "claude-opus-4-1".to_owned(),
                    aliases: vec!["claude-opus".to_owned()],
                    provider: ProviderProtocol::AnthropicMessages,
                    capabilities: ModelCapabilities {
                        context_window: ANTHROPIC_CONTEXT_WINDOW,
                        max_output_tokens: 32_000,
                        supports_reasoning: true,
                        supports_vision: true,
                        supports_json_schema: false,
                        ..ModelCapabilities::default()
                    },
                    input_cost_per_million: 15.0,
                    output_cost_per_million: 75.0,
                },
            ],
        }
    }

    /// 使用自定义模型条目创建目录。
    pub fn with_models(models: Vec<ModelDescriptor>) -> Self {
        Self { models }
    }
}

impl ModelCatalog for StaticModelCatalog {
    fn list(&self) -> Vec<ModelDescriptor> {
        self.models.clone()
    }

    fn resolve(&self, alias: &str) -> Result<ModelDescriptor, CatalogError> {
        self.models
            .iter()
            .find(|model| {
                model.id == alias || model.aliases.iter().any(|candidate| candidate == alias)
            })
            .cloned()
            .ok_or_else(|| CatalogError::NotFound(alias.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::{ModelCatalog, StaticModelCatalog};
    use crate::harness::provider::ProviderProtocol;

    #[test]
    fn builtin_catalog_resolves_alias_and_reports_protocol() {
        let catalog = StaticModelCatalog::builtin();
        let model = catalog.resolve("default").expect("默认别名可解析");
        assert_eq!(model.id, "gpt-4o-mini");
        assert_eq!(model.provider, ProviderProtocol::OpenAiChat);
        assert!(model.capabilities.supports_tools);
        assert!(catalog.resolve("missing-model").is_err());
        assert!(!catalog.list().is_empty());
    }
}
