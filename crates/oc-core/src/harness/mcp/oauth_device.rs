//! MCP OAuth 设备授权流程（RFC 8628）：设备码申请、轮询等待与令牌持久化。

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rmcp::transport::auth::{CredentialStore, OAuthTokenResponse, StoredCredentials};
use serde::Deserialize;

use super::McpOAuthConfig;
use super::config::oauth_callback_timeout_ms;
use super::error::McpError;
use super::oauth_store::PersistentOAuthStore;

const DEVICE_CODE_GRANT_TYPE: &str = "urn:ietf:params:oauth:grant-type:device_code";
const WELL_KNOWN_OAUTH_PATH: &str = "/.well-known/oauth-authorization-server";
const WELL_KNOWN_OPENID_PATH: &str = "/.well-known/openid-configuration";
const DEFAULT_POLL_INTERVAL_MS: u64 = 5_000;
const SLOW_DOWN_STEP_MS: u64 = 5_000;
const HTTP_TIMEOUT_SECS: u64 = 30;

#[derive(Debug, Deserialize)]
struct DeviceAuthorization {
    device_code: String,
    user_code: String,
    verification_uri: String,
    #[serde(default)]
    verification_uri_complete: Option<String>,
    #[serde(default)]
    expires_in: Option<u64>,
    #[serde(default)]
    interval: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
struct OAuthMetadata {
    #[serde(default)]
    device_authorization_endpoint: Option<String>,
    #[serde(default)]
    token_endpoint: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OAuthErrorBody {
    error: String,
    #[serde(default)]
    error_description: Option<String>,
}

/// 使用默认持久凭据存储执行设备授权流程。
pub(crate) async fn authorize_device(
    server_url: &str,
    oauth: &McpOAuthConfig,
) -> Result<(), McpError> {
    let store = PersistentOAuthStore::for_server(server_url);
    authorize_device_with_store(server_url, oauth, &store).await
}

/// 使用注入的凭据存储执行设备授权流程（测试可注入临时文件存储）。
pub(crate) async fn authorize_device_with_store(
    server_url: &str,
    oauth: &McpOAuthConfig,
    store: &dyn CredentialStore,
) -> Result<(), McpError> {
    let client_id = resolve_client_id(oauth)?;
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
        .no_proxy()
        .build()
        .map_err(|error| McpError::Auth(format!("创建 OAuth HTTP 客户端失败：{error}")))?;
    let (device_url, token_url) = resolve_endpoints(&http, server_url, oauth).await?;
    let authorization = request_device_code(&http, &device_url, &client_id, oauth).await?;
    let verification = authorization
        .verification_uri_complete
        .as_deref()
        .unwrap_or(&authorization.verification_uri);
    tracing::info!(
        server = %server_url,
        user_code = %authorization.user_code,
        verification_uri = %verification,
        "请在浏览器完成 MCP OAuth 设备授权"
    );
    let mut interval_ms = oauth
        .device_poll_interval_ms
        .unwrap_or_else(|| {
            authorization
                .interval
                .map(|seconds| seconds.saturating_mul(1_000))
                .unwrap_or(DEFAULT_POLL_INTERVAL_MS)
        })
        .max(1);
    let timeout_ms = oauth_callback_timeout_ms(oauth).min(
        authorization
            .expires_in
            .map_or(u64::MAX, |s| s.saturating_mul(1_000)),
    );
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        if Instant::now() >= deadline {
            return Err(McpError::Auth("等待 MCP OAuth 设备授权超时".to_owned()));
        }
        tokio::time::sleep(Duration::from_millis(interval_ms)).await;
        match poll_token(&http, &token_url, &client_id, &authorization.device_code).await? {
            DevicePoll::Token(token) => {
                let stored = StoredCredentials::new(
                    client_id,
                    Some(token),
                    oauth.scopes.clone(),
                    Some(now_epoch_secs()),
                );
                store
                    .save(stored)
                    .await
                    .map_err(|error| McpError::Auth(error.to_string()))?;
                return Ok(());
            }
            DevicePoll::Pending => {}
            DevicePoll::SlowDown => interval_ms = interval_ms.saturating_add(SLOW_DOWN_STEP_MS),
            DevicePoll::Denied(reason) => {
                return Err(McpError::Auth(format!(
                    "MCP OAuth 设备授权被拒绝：{reason}"
                )));
            }
            DevicePoll::Expired => {
                return Err(McpError::Auth(
                    "MCP OAuth 设备码已过期，请重新发起授权".to_owned(),
                ));
            }
        }
    }
}

fn resolve_client_id(oauth: &McpOAuthConfig) -> Result<String, McpError> {
    if !oauth.client_id.trim().is_empty() {
        return Ok(oauth.client_id.clone());
    }
    oauth.client_metadata_url.clone().ok_or_else(|| {
        McpError::InvalidConfig("设备码流程缺少 client_id 或 client_metadata_url".to_owned())
    })
}

async fn resolve_endpoints(
    http: &reqwest::Client,
    server_url: &str,
    oauth: &McpOAuthConfig,
) -> Result<(String, String), McpError> {
    let metadata = if oauth.device_authorization_url.is_some() && oauth.token_url.is_some() {
        OAuthMetadata::default()
    } else {
        discover_metadata(http, server_url).await?
    };
    let device_url = oauth
        .device_authorization_url
        .clone()
        .or(metadata.device_authorization_endpoint)
        .ok_or_else(|| McpError::Auth("未配置或发现 device_authorization_endpoint".to_owned()))?;
    let token_url = oauth
        .token_url
        .clone()
        .or(metadata.token_endpoint)
        .ok_or_else(|| McpError::Auth("未配置或发现 token_endpoint".to_owned()))?;
    Ok((device_url, token_url))
}

async fn discover_metadata(
    http: &reqwest::Client,
    server_url: &str,
) -> Result<OAuthMetadata, McpError> {
    let parsed = reqwest::Url::parse(server_url)
        .map_err(|error| McpError::Auth(format!("MCP 服务器 URL 非法：{error}")))?;
    let mut origin = format!(
        "{}://{}",
        parsed.scheme(),
        parsed.host_str().unwrap_or_default()
    );
    if let Some(port) = parsed.port() {
        origin = format!("{origin}:{port}");
    }
    for path in [WELL_KNOWN_OAUTH_PATH, WELL_KNOWN_OPENID_PATH] {
        let url = format!("{origin}{path}");
        let Ok(response) = http.get(&url).send().await else {
            continue;
        };
        if !response.status().is_success() {
            continue;
        }
        let Ok(body) = response.text().await else {
            continue;
        };
        if let Ok(metadata) = serde_json::from_str::<OAuthMetadata>(&body) {
            return Ok(metadata);
        }
    }
    Ok(OAuthMetadata::default())
}

async fn request_device_code(
    http: &reqwest::Client,
    device_url: &str,
    client_id: &str,
    oauth: &McpOAuthConfig,
) -> Result<DeviceAuthorization, McpError> {
    let mut form: Vec<(&str, String)> = vec![("client_id", client_id.to_owned())];
    if !oauth.scopes.is_empty() {
        form.push(("scope", oauth.scopes.join(" ")));
    }
    if let Some(resource) = &oauth.resource {
        form.push(("resource", resource.clone()));
    }
    let response = http
        .post(device_url)
        .form(&form)
        .send()
        .await
        .map_err(|error| McpError::Auth(format!("设备授权请求失败：{error}")))?;
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(McpError::Auth(format!(
            "设备授权端点返回 {status}：{}",
            oauth_error_detail(&body)
        )));
    }
    serde_json::from_str(&body)
        .map_err(|error| McpError::Auth(format!("设备授权响应解析失败：{error}")))
}

enum DevicePoll {
    Token(OAuthTokenResponse),
    Pending,
    SlowDown,
    Denied(String),
    Expired,
}

async fn poll_token(
    http: &reqwest::Client,
    token_url: &str,
    client_id: &str,
    device_code: &str,
) -> Result<DevicePoll, McpError> {
    let form = [
        ("grant_type", DEVICE_CODE_GRANT_TYPE),
        ("device_code", device_code),
        ("client_id", client_id),
    ];
    let response = http
        .post(token_url)
        .form(&form)
        .send()
        .await
        .map_err(|error| McpError::Auth(format!("设备令牌轮询失败：{error}")))?;
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    if status.is_success() {
        let token: OAuthTokenResponse = serde_json::from_str(&body)
            .map_err(|error| McpError::Auth(format!("设备令牌响应解析失败：{error}")))?;
        return Ok(DevicePoll::Token(token));
    }
    let error: OAuthErrorBody = serde_json::from_str(&body)
        .map_err(|_| McpError::Auth(format!("设备令牌端点返回 {status}：{body}")))?;
    Ok(match error.error.as_str() {
        "authorization_pending" => DevicePoll::Pending,
        "slow_down" => DevicePoll::SlowDown,
        "expired_token" => DevicePoll::Expired,
        "access_denied" => DevicePoll::Denied(
            error
                .error_description
                .unwrap_or_else(|| "access_denied".to_owned()),
        ),
        other => {
            return Err(McpError::Auth(format!(
                "设备令牌端点错误：{other} {}",
                error.error_description.unwrap_or_default()
            )));
        }
    })
}

fn oauth_error_detail(body: &str) -> String {
    serde_json::from_str::<OAuthErrorBody>(body)
        .map(|error| error.error_description.unwrap_or(error.error))
        .unwrap_or_else(|_| body.to_owned())
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
