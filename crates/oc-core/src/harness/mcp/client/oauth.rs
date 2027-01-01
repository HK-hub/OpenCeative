//! MCP OAuth 认证流程：客户端凭据（SEP-1046）与授权码 + PKCE 环回回调。

use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rmcp::transport::auth::{
    AuthorizationManager, AuthorizationRequest, ClientCredentialsConfig, CredentialStore,
    OAuthState, StoredCredentials,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::harness::credentials::{CredentialProvider, ExposeSecret};
use crate::harness::mcp::config::oauth_callback_timeout_ms;
use crate::harness::mcp::oauth_store::PersistentOAuthStore;
use crate::harness::mcp::{McpError, McpOAuthConfig, McpOAuthFlow};

const DEFAULT_CALLBACK_HOST: &str = "127.0.0.1";
const DEFAULT_CALLBACK_PATH: &str = "/callback";
const CLIENT_NAME: &str = "OpenCreative";
const CALLBACK_READ_BYTES: usize = 8_192;

/// 按配置流程构造已授权的 `AuthorizationManager`。
pub(super) async fn authorization_manager(
    url: &str,
    oauth: &McpOAuthConfig,
    credentials: &dyn CredentialProvider,
) -> Result<AuthorizationManager, McpError> {
    match oauth.flow {
        McpOAuthFlow::ClientCredentials => client_credentials(url, oauth, credentials).await,
        McpOAuthFlow::AuthorizationCode => authorization_code(url, oauth, credentials).await,
        McpOAuthFlow::DeviceCode => device_code(url, oauth).await,
    }
}

async fn client_credentials(
    url: &str,
    oauth: &McpOAuthConfig,
    credentials: &dyn CredentialProvider,
) -> Result<AuthorizationManager, McpError> {
    let secret = credentials
        .resolve(&oauth.client_secret_ref)
        .map_err(|error| McpError::Auth(error.to_string()))?;
    let mut state = OAuthState::new(url, None).await.map_err(auth_error)?;
    state
        .authenticate_client_credentials(ClientCredentialsConfig::ClientSecret {
            client_id: oauth.client_id.clone(),
            client_secret: secret.expose_secret().to_owned(),
            scopes: oauth.scopes.clone(),
            resource: oauth.resource.clone(),
        })
        .await
        .map_err(auth_error)?;
    state
        .into_authorization_manager()
        .ok_or_else(|| McpError::Auth("OAuth 状态机未进入 Authorized".to_owned()))
}

async fn authorization_code(
    url: &str,
    oauth: &McpOAuthConfig,
    credentials: &dyn CredentialProvider,
) -> Result<AuthorizationManager, McpError> {
    let store = PersistentOAuthStore::for_server(url);
    let mut state = OAuthState::new(url, None).await.map_err(auth_error)?;
    if let Some(stored) = store.load().await.map_err(auth_error)?
        && let Some(token) = stored.token_response.clone()
    {
        if state
            .set_credentials(&stored.client_id, token)
            .await
            .is_ok()
            && let Some(mut manager) = state.into_authorization_manager()
        {
            manager.set_credential_store(store);
            return Ok(manager);
        }
        tracing::warn!("缓存的 MCP OAuth 凭据不可用，重新发起交互式授权");
        state = OAuthState::new(url, None).await.map_err(auth_error)?;
    }
    let secret = if oauth.client_secret_ref.trim().is_empty() {
        None
    } else {
        Some(
            credentials
                .resolve(&oauth.client_secret_ref)
                .map_err(|error| McpError::Auth(error.to_string()))?
                .expose_secret()
                .to_owned(),
        )
    };
    let (listener, redirect_uri, callback_path) = bind_callback_listener(oauth).await?;
    let mut request = AuthorizationRequest::new(redirect_uri).with_scopes(oauth.scopes.clone());
    if oauth.client_id.trim().is_empty() {
        if let Some(metadata_url) = &oauth.client_metadata_url {
            request = request.with_client_metadata_url(metadata_url.clone());
        } else {
            request = request.with_client_name(CLIENT_NAME);
        }
    } else {
        request = request.with_preregistered_client(oauth.client_id.clone());
        if let Some(secret) = secret {
            request = request.with_client_secret(secret);
        }
    }
    state
        .start_authorization(request)
        .await
        .map_err(auth_error)?;
    let auth_url = state.get_authorization_url().await.map_err(auth_error)?;
    tracing::info!(server = %url, "请完成 MCP OAuth 授权：{auth_url}");
    if oauth.open_browser
        && let Err(error) = open_browser(&auth_url)
    {
        tracing::warn!(error = %error, "自动打开浏览器失败，请手动复制授权链接");
    }
    let timeout = Duration::from_millis(oauth_callback_timeout_ms(oauth));
    let callback_url = tokio::time::timeout(timeout, wait_for_callback(listener, &callback_path))
        .await
        .map_err(|_| McpError::Auth("等待 MCP OAuth 回调超时".to_owned()))??;
    state
        .handle_callback_url(&callback_url)
        .await
        .map_err(auth_error)?;
    let (client_id, token) = state.get_credentials().await.map_err(auth_error)?;
    if let Some(token) = token {
        let stored = StoredCredentials::new(
            client_id,
            Some(token),
            oauth.scopes.clone(),
            Some(now_epoch_secs()),
        );
        if let Err(error) = store.save(stored).await {
            tracing::warn!(error = %error, "持久化 MCP OAuth 凭据失败，本次会话仍可继续");
        }
    }
    let mut manager = state
        .into_authorization_manager()
        .ok_or_else(|| McpError::Auth("OAuth 状态机未进入 Authorized".to_owned()))?;
    manager.set_credential_store(store);
    Ok(manager)
}

async fn device_code(url: &str, oauth: &McpOAuthConfig) -> Result<AuthorizationManager, McpError> {
    let store = PersistentOAuthStore::for_server(url);
    let mut state = OAuthState::new(url, None).await.map_err(auth_error)?;
    if let Some(stored) = store.load().await.map_err(auth_error)?
        && let Some(token) = stored.token_response.clone()
        && state
            .set_credentials(&stored.client_id, token)
            .await
            .is_ok()
        && let Some(mut manager) = state.into_authorization_manager()
    {
        manager.set_credential_store(store);
        return Ok(manager);
    }
    state = OAuthState::new(url, None).await.map_err(auth_error)?;
    crate::harness::mcp::oauth_device::authorize_device(url, oauth).await?;
    let stored = store
        .load()
        .await
        .map_err(auth_error)?
        .ok_or_else(|| McpError::Auth("设备授权完成后未找到持久化凭据".to_owned()))?;
    let token = stored
        .token_response
        .ok_or_else(|| McpError::Auth("设备授权凭据缺少令牌".to_owned()))?;
    state
        .set_credentials(&stored.client_id, token)
        .await
        .map_err(auth_error)?;
    let mut manager = state
        .into_authorization_manager()
        .ok_or_else(|| McpError::Auth("OAuth 状态机未进入 Authorized".to_owned()))?;
    manager.set_credential_store(store);
    Ok(manager)
}

fn auth_error(error: rmcp::transport::auth::AuthError) -> McpError {
    McpError::Auth(error.to_string())
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

async fn bind_callback_listener(
    oauth: &McpOAuthConfig,
) -> Result<(TcpListener, String, String), McpError> {
    let (host, port, path) = match &oauth.redirect_uri {
        Some(uri) => {
            let parsed = reqwest::Url::parse(uri).map_err(|error| {
                McpError::InvalidConfig(format!("OAuth redirect_uri 非法：{error}"))
            })?;
            let host = parsed
                .host_str()
                .unwrap_or(DEFAULT_CALLBACK_HOST)
                .to_owned();
            let port = parsed.port().ok_or_else(|| {
                McpError::InvalidConfig("OAuth redirect_uri 必须包含端口".to_owned())
            })?;
            let path = if parsed.path().is_empty() {
                DEFAULT_CALLBACK_PATH.to_owned()
            } else {
                parsed.path().to_owned()
            };
            (host, port, path)
        }
        None => (
            DEFAULT_CALLBACK_HOST.to_owned(),
            0,
            DEFAULT_CALLBACK_PATH.to_owned(),
        ),
    };
    let bind_host = if host == "localhost" {
        DEFAULT_CALLBACK_HOST
    } else {
        host.as_str()
    };
    let listener = TcpListener::bind((bind_host, port))
        .await
        .map_err(|error| McpError::Auth(format!("绑定 OAuth 回调端口失败：{error}")))?;
    let redirect_uri = match &oauth.redirect_uri {
        Some(uri) => uri.clone(),
        None => {
            let actual_port = listener
                .local_addr()
                .map_err(|error| McpError::Auth(format!("读取 OAuth 回调端口失败：{error}")))?
                .port();
            format!("http://{DEFAULT_CALLBACK_HOST}:{actual_port}{path}")
        }
    };
    Ok((listener, redirect_uri, path))
}

async fn wait_for_callback(listener: TcpListener, expected_path: &str) -> Result<String, McpError> {
    loop {
        let (mut stream, _) = listener
            .accept()
            .await
            .map_err(|error| McpError::Auth(format!("等待 OAuth 回调失败：{error}")))?;
        let mut buffer = vec![0_u8; CALLBACK_READ_BYTES];
        let read = stream
            .read(&mut buffer)
            .await
            .map_err(|error| McpError::Auth(format!("读取 OAuth 回调失败：{error}")))?;
        let request = String::from_utf8_lossy(&buffer[..read]);
        let Some(line) = request.lines().next() else {
            continue;
        };
        let mut parts = line.split_whitespace();
        let method = parts.next().unwrap_or_default();
        let target = parts.next().unwrap_or_default();
        if method != "GET" {
            respond(&mut stream, 400, "仅支持 GET 回调").await;
            continue;
        }
        let Ok(url) = reqwest::Url::parse(&format!("http://127.0.0.1{target}")) else {
            respond(&mut stream, 400, "回调 URL 非法").await;
            continue;
        };
        if url.path() != expected_path {
            respond(&mut stream, 404, "OAuth 回调路径不匹配").await;
            continue;
        }
        let params: std::collections::BTreeMap<String, String> = url
            .query_pairs()
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect();
        if let Some(error) = params.get("error") {
            let detail = params
                .get("error_description")
                .map(String::as_str)
                .unwrap_or(error.as_str());
            respond(
                &mut stream,
                400,
                "OAuth 授权失败，请返回 OpenCreative 查看日志",
            )
            .await;
            return Err(McpError::Auth(format!("OAuth 授权被拒绝：{detail}")));
        }
        if !params.contains_key("code") || !params.contains_key("state") {
            respond(&mut stream, 400, "OAuth 回调缺少 code/state").await;
            continue;
        }
        respond(
            &mut stream,
            200,
            "授权完成，请关闭本页面并返回 OpenCreative。",
        )
        .await;
        return Ok(format!("http://127.0.0.1{target}"));
    }
}

async fn respond(stream: &mut tokio::net::TcpStream, status: u16, message: &str) {
    let reason = if status == 200 { "OK" } else { "Bad Request" };
    let body = format!("<!doctype html><html><body><p>{message}</p></body></html>");
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.flush().await;
}

fn open_browser(url: &str) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("cmd");
        command.args(["/C", "start", "", url]);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        command.arg(url);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(url);
        command
    };
    command.spawn().map(|_| ())
}
