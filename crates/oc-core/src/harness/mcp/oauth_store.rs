//! MCP OAuth 令牌持久化：受限权限文件存储（`0600` 语义，按服务器 URL 哈希分文件）。
//!
//! OAuth 访问/刷新令牌属于凭据：禁止进入普通配置、SQLite、日志、错误或测试快照；
//! 本存储仅写入用户应用数据目录的独立子目录，并在 Unix 上强制 `0600` 权限。

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use ring::digest::{SHA256, digest};
use rmcp::transport::auth::{AuthError, CredentialStore, StoredCredentials};

use crate::harness::checkpoint::default_app_data_dir;

const OAUTH_DIR: &str = "mcp-oauth";
const TEMP_SUFFIX: &str = "json.tmp";

/// 按服务器 URL 隔离的持久 OAuth 凭据存储。
#[derive(Debug, Clone)]
pub(crate) struct PersistentOAuthStore {
    path: PathBuf,
}

impl PersistentOAuthStore {
    /// 为指定 MCP 服务器 URL 构造存储路径（SHA-256 哈希避免文件名泄漏 URL）。
    pub(crate) fn for_server(server_url: &str) -> Self {
        let hash = digest(&SHA256, server_url.as_bytes());
        let mut key = String::with_capacity(hash.as_ref().len() * 2);
        for byte in hash.as_ref() {
            use std::fmt::Write as _;
            let _ = write!(&mut key, "{byte:02x}");
        }
        Self {
            path: default_app_data_dir()
                .join(OAUTH_DIR)
                .join(format!("{key}.json")),
        }
    }

    /// 使用显式文件路径构造存储（测试或自定义目录）。
    #[cfg(test)]
    pub(crate) fn at(path: PathBuf) -> Self {
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

fn auth_error(context: &str, error: impl std::fmt::Display) -> AuthError {
    AuthError::InternalError(format!("{context}：{error}"))
}

#[async_trait]
impl CredentialStore for PersistentOAuthStore {
    async fn load(&self) -> Result<Option<StoredCredentials>, AuthError> {
        let path = self.path().to_path_buf();
        match tokio::fs::read_to_string(&path).await {
            Ok(content) => serde_json::from_str(&content)
                .map(Some)
                .map_err(|error| auth_error("解析 MCP OAuth 凭据失败", error)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(auth_error("读取 MCP OAuth 凭据失败", error)),
        }
    }

    async fn save(&self, credentials: StoredCredentials) -> Result<(), AuthError> {
        let path = self.path().to_path_buf();
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|error| auth_error("创建 MCP OAuth 凭据目录失败", error))?;
        }
        let bytes = serde_json::to_vec(&credentials)
            .map_err(|error| auth_error("序列化 MCP OAuth 凭据失败", error))?;
        let temp = path.with_extension(TEMP_SUFFIX);
        tokio::fs::write(&temp, bytes)
            .await
            .map_err(|error| auth_error("写入 MCP OAuth 凭据失败", error))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            tokio::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600))
                .await
                .map_err(|error| auth_error("设置 MCP OAuth 凭据权限失败", error))?;
        }
        tokio::fs::rename(&temp, &path)
            .await
            .map_err(|error| auth_error("替换 MCP OAuth 凭据失败", error))?;
        Ok(())
    }

    async fn clear(&self) -> Result<(), AuthError> {
        match tokio::fs::remove_file(self.path()).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(auth_error("清除 MCP OAuth 凭据失败", error)),
        }
    }
}
