//! 单搜索引擎 provider 接口与元数据。

use crate::harness::execution::CancelToken;

use super::super::types::{WebFuture, WebSearchError, WebSearchRequest, WebSearchResponse};
use super::ids::WebSearchProviderId;

/// 单个搜索引擎 provider 的适配器接口。
///
/// 实现只负责协议调用、取消/超时与响应归一化；策略、审批、结果截断与
/// Spill 继续由统一 `ToolExecutor` 管线处理。
pub trait WebSearchProvider: Send + Sync {
    /// 返回该实现的稳定 provider 标识。
    fn id(&self) -> WebSearchProviderId;

    /// 本地可用性检查（不得发起网络请求）；auto 模式用于过滤缺失凭据的候选。
    fn is_available(&self, _request: &WebSearchRequest) -> bool {
        true
    }

    /// 执行一次搜索并返回归一化结果。
    fn search(
        &self,
        request: WebSearchRequest,
        cancel: CancelToken,
    ) -> WebFuture<'_, Result<WebSearchResponse, WebSearchError>>;
}

/// 供设置页、RPC 与路由发现使用的 provider 元数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSearchProviderInfo {
    /// provider 稳定标识。
    pub id: WebSearchProviderId,
    /// 展示名称。
    pub display_name: &'static str,
    /// 是否需要 API Key 凭据。
    pub requires_credential: bool,
    /// 默认读取的 API Key 环境变量名。
    pub credential_env: Option<&'static str>,
    /// 默认端点 URL。
    pub default_endpoint: &'static str,
}

impl From<WebSearchProviderId> for WebSearchProviderInfo {
    fn from(id: WebSearchProviderId) -> Self {
        Self {
            id,
            display_name: id.display_name(),
            requires_credential: id.requires_credential(),
            credential_env: id.credential_env(),
            default_endpoint: id.default_endpoint(),
        }
    }
}
