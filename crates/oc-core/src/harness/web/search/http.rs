//! 搜索 provider 共享安全 HTTP 客户端包装。

use reqwest::Client;

use super::super::security::public_client_builder;
use super::super::types::WebSearchError;

/// 共享同一个连接池与 SSRF/DNS 安全策略的 HTTP 客户端。
#[derive(Clone)]
pub(super) struct SearchHttp {
    client: Result<Client, String>,
}

impl SearchHttp {
    /// 构造默认安全客户端（禁用环境代理与自动重定向，使用公网 DNS 解析器）。
    pub(super) fn builtin() -> Self {
        Self {
            client: public_client_builder()
                .build()
                .map_err(|error| error.to_string()),
        }
    }

    /// 使用外部客户端（测试或显式代理场景）。
    pub(super) fn from_client(client: Client) -> Self {
        Self { client: Ok(client) }
    }

    /// 返回可用客户端，初始化失败时返回分类错误。
    pub(super) fn client(&self) -> Result<&Client, WebSearchError> {
        self.client
            .as_ref()
            .map_err(|error| WebSearchError::Client(error.clone()))
    }
}
