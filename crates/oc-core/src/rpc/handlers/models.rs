//! 模型目录查询与远端刷新 RPC。

use std::time::Duration;

use oc_protocol::{
    JsonRpcErrorCode, ModelCapabilitiesDto, ModelDescriptorDto, ModelListParams, ModelListResult,
    RequestId, RpcResponse,
};
use serde_json::Value;

use super::super::response::{parse_params, rpc_error, rpc_success};
use super::super::service::CoreService;
use crate::config_system::{
    ConfigResolver, EffectiveScope, KEY_PROVIDER_ANTHROPIC_API_KEY,
    KEY_PROVIDER_ANTHROPIC_BASE_URL, KEY_PROVIDER_MODEL_CATALOG, KEY_PROVIDER_OPENAI_API_KEY,
    KEY_PROVIDER_OPENAI_BASE_URL, KEY_PROVIDER_PROTOCOL,
};
use crate::harness::credentials::{CompositeCredentialProvider, CredentialProvider, ExposeSecret};
use crate::harness::provider::{
    ModelCapabilities, ModelCatalog, ModelDescriptor, ProviderProtocol, StaticModelCatalog,
    default_capabilities,
};

const DEFAULT_OPENAI_BASE: &str = "https://api.openai.com/v1";
const DEFAULT_ANTHROPIC_BASE: &str = "https://api.anthropic.com";
const MODELS_PATH: &str = "/models";
const ANTHROPIC_MODELS_PATH: &str = "/v1/models";
const ANTHROPIC_VERSION: &str = "2023-06-01";
const REFRESH_TIMEOUT_SECS: u64 = 15;

impl CoreService {
    pub(in crate::rpc) async fn handle_model_list(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: ModelListParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let mut models = StaticModelCatalog::builtin().list();
        if let Err(response) = self.merge_configured_models(id.clone(), &mut models).await {
            return *response;
        }
        if params.refresh
            && let Err(response) = self.merge_remote_models(id.clone(), &mut models).await
        {
            return *response;
        }
        models.sort_by(|left, right| left.id.cmp(&right.id));
        rpc_success(
            id,
            &ModelListResult {
                models: models.iter().map(descriptor_dto).collect(),
            },
        )
    }

    async fn merge_configured_models(
        &self,
        id: RequestId,
        models: &mut Vec<ModelDescriptor>,
    ) -> Result<(), Box<RpcResponse>> {
        let resolved = self
            .config_service
            .resolve(KEY_PROVIDER_MODEL_CATALOG, &EffectiveScope::default())
            .await
            .map_err(|error| {
                Box::new(rpc_error(
                    id.clone(),
                    JsonRpcErrorCode::INTERNAL_ERROR,
                    format!("读取模型目录配置失败：{error}"),
                ))
            })?;
        let configured: Vec<ModelDescriptor> =
            serde_json::from_value(resolved.value).map_err(|error| {
                Box::new(rpc_error(
                    id,
                    JsonRpcErrorCode::INVALID_PARAMS,
                    format!("模型目录配置无效：{error}"),
                ))
            })?;
        for descriptor in configured {
            if let Some(existing) = models.iter_mut().find(|model| model.id == descriptor.id) {
                *existing = descriptor;
            } else {
                models.push(descriptor);
            }
        }
        Ok(())
    }

    async fn merge_remote_models(
        &self,
        id: RequestId,
        models: &mut Vec<ModelDescriptor>,
    ) -> Result<(), Box<RpcResponse>> {
        let error_id = id;
        let protocol_raw = self
            .config_value(KEY_PROVIDER_PROTOCOL)
            .await
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_else(|| "openai_chat".to_owned());
        let protocol =
            ProviderProtocol::parse(&protocol_raw).unwrap_or(ProviderProtocol::OpenAiChat);
        let (base_key, default_base, api_key, path) = match protocol {
            ProviderProtocol::AnthropicMessages => (
                KEY_PROVIDER_ANTHROPIC_BASE_URL,
                DEFAULT_ANTHROPIC_BASE,
                self.provider_api_key(KEY_PROVIDER_ANTHROPIC_API_KEY, "ANTHROPIC_API_KEY")
                    .await,
                ANTHROPIC_MODELS_PATH,
            ),
            _ => (
                KEY_PROVIDER_OPENAI_BASE_URL,
                DEFAULT_OPENAI_BASE,
                self.provider_api_key(KEY_PROVIDER_OPENAI_API_KEY, "OPENAI_API_KEY")
                    .await,
                MODELS_PATH,
            ),
        };
        let base_url = self
            .config_value(base_key)
            .await
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_else(|| default_base.to_owned());
        let Some(api_key) = api_key else {
            return Err(Box::new(rpc_error(
                error_id.clone(),
                JsonRpcErrorCode::PROVIDER_NOT_CONFIGURED,
                "未配置 Provider API Key，无法刷新模型目录",
            )));
        };
        let url = format!(
            "{}/{}",
            base_url.trim_end_matches('/'),
            path.trim_start_matches('/')
        );
        let client = reqwest::Client::new();
        let mut request = client
            .get(url)
            .timeout(Duration::from_secs(REFRESH_TIMEOUT_SECS));
        if protocol == ProviderProtocol::AnthropicMessages {
            request = request
                .header("x-api-key", api_key)
                .header("anthropic-version", ANTHROPIC_VERSION);
        } else {
            request = request.bearer_auth(api_key);
        }
        let response = request.send().await.map_err(|error| {
            Box::new(rpc_error(
                error_id.clone(),
                JsonRpcErrorCode::PROVIDER_ERROR,
                format!("刷新模型目录失败：{error}"),
            ))
        })?;
        if !response.status().is_success() {
            return Err(Box::new(rpc_error(
                error_id.clone(),
                JsonRpcErrorCode::PROVIDER_ERROR,
                format!("刷新模型目录失败：HTTP {}", response.status()),
            )));
        }
        let payload: RemoteModels = response.json().await.map_err(|error| {
            Box::new(rpc_error(
                error_id.clone(),
                JsonRpcErrorCode::PROVIDER_ERROR,
                format!("解析模型目录响应失败：{error}"),
            ))
        })?;
        for remote in payload.data {
            let id = remote.id.trim().to_owned();
            if id.is_empty() || models.iter().any(|model| model.id == id) {
                continue;
            }
            models.push(ModelDescriptor {
                aliases: Vec::new(),
                provider: protocol,
                capabilities: default_capabilities(&id),
                input_cost_per_million: 0.0,
                output_cost_per_million: 0.0,
                cache_read_cost_per_million: 0.0,
                cache_write_cost_per_million: 0.0,
                id,
            });
        }
        Ok(())
    }

    async fn config_value(&self, key: &str) -> Option<Value> {
        self.config_service
            .resolve(key, &EffectiveScope::default())
            .await
            .ok()
            .map(|resolved| resolved.value)
    }

    async fn provider_api_key(&self, config_key: &str, env_key: &str) -> Option<String> {
        if let Some(reference) = self
            .config_value(config_key)
            .await
            .and_then(|value| value.as_str().map(str::to_owned))
            && !reference.trim().is_empty()
        {
            let credentials = CompositeCredentialProvider::builtin();
            if let Ok(secret) = credentials.resolve(reference.trim()) {
                return Some(secret.expose_secret().to_owned());
            }
        }
        std::env::var(env_key)
            .ok()
            .filter(|value| !value.trim().is_empty())
    }
}

#[derive(Debug, serde::Deserialize)]
struct RemoteModels {
    data: Vec<RemoteModel>,
}

#[derive(Debug, serde::Deserialize)]
struct RemoteModel {
    id: String,
}

fn descriptor_dto(descriptor: &ModelDescriptor) -> ModelDescriptorDto {
    ModelDescriptorDto {
        id: descriptor.id.clone(),
        aliases: descriptor.aliases.clone(),
        provider: descriptor.provider.as_str().to_owned(),
        capabilities: capabilities_dto(&descriptor.capabilities),
        input_cost_per_million: descriptor.input_cost_per_million,
        output_cost_per_million: descriptor.output_cost_per_million,
        cache_read_cost_per_million: descriptor.cache_read_cost_per_million,
        cache_write_cost_per_million: descriptor.cache_write_cost_per_million,
    }
}

fn capabilities_dto(capabilities: &ModelCapabilities) -> ModelCapabilitiesDto {
    ModelCapabilitiesDto {
        context_window: capabilities.context_window,
        max_output_tokens: capabilities.max_output_tokens,
        supports_tools: capabilities.supports_tools,
        supports_streaming: capabilities.supports_streaming,
        supports_reasoning: capabilities.supports_reasoning,
        supports_vision: capabilities.supports_vision,
        supports_json_schema: capabilities.supports_json_schema,
        supports_prompt_cache: capabilities.supports_prompt_cache,
    }
}
