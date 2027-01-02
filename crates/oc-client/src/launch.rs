//! Core 启动器：连接既有 Core 或在需要时拉起 `opencreative-core serve`。
//!
//! 安全不变量：认证 Token 仅通过子进程环境变量 `OPENCREATIVE_TOKEN` 传递，
//! 不写入命令行参数、日志或错误信息；由本客户端拉起的 Core 在客户端退出时终止。

#[cfg(windows)]
use std::collections::hash_map::DefaultHasher;
#[cfg(windows)]
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::process::Command;

use crate::client::{CoreClient, CoreClientOptions};
use crate::error::ClientError;

/// 默认等待 Core 就绪超时（毫秒）。
pub const DEFAULT_CORE_STARTUP_TIMEOUT_MS: u64 = 15_000;
const STARTUP_POLL_INTERVAL_MS: u64 = 100;
const APP_DIR_NAME: &str = ".opencreative";
const APP_DATABASE_NAME: &str = "opencreative.db";
#[cfg(windows)]
const CORE_BINARY_NAME: &str = "opencreative-core.exe";
#[cfg(not(windows))]
const CORE_BINARY_NAME: &str = "opencreative-core";
/// 指定 Core 可执行文件路径的环境变量。
pub const ENV_CORE_BINARY: &str = "OPENCREATIVE_CORE_BIN";
/// Core 认证 Token 环境变量（CLI `serve` 读取）。
pub const ENV_AUTH_TOKEN: &str = "OPENCREATIVE_TOKEN";

/// 连接或拉起 Core 的选项。
#[derive(Debug, Clone)]
pub struct CoreLaunchOptions {
    /// SQLite 数据库路径；省略时使用 `~/.opencreative/opencreative.db`。
    pub database: Option<PathBuf>,
    /// 本地 IPC 端点；省略时使用按用户隔离的默认端点。
    pub endpoint: Option<String>,
    /// Core 可执行文件；省略时读取环境变量或同目录 `opencreative-core`。
    pub core_binary: Option<PathBuf>,
    /// 可选默认模型覆盖（传给 `serve --model`）。
    pub model: Option<String>,
    /// 可选 Provider base URL 覆盖（传给 `serve --base-url`）。
    pub base_url: Option<String>,
    /// 可选认证 Token；省略时每次生成随机 Token（仅内存与环境传递）。
    pub auth_token: Option<String>,
    /// 可选客户端标识；省略时生成 `tui-<uuid>`（调用方可持久化复用）。
    pub client_id: Option<String>,
    /// 启动等待超时（毫秒）。
    pub startup_timeout_ms: u64,
}

impl Default for CoreLaunchOptions {
    fn default() -> Self {
        Self {
            database: None,
            endpoint: None,
            core_binary: None,
            model: None,
            base_url: None,
            auth_token: None,
            client_id: None,
            startup_timeout_ms: DEFAULT_CORE_STARTUP_TIMEOUT_MS,
        }
    }
}

/// 默认数据库路径：`~/.opencreative/opencreative.db`。
pub fn default_database_path() -> PathBuf {
    home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(APP_DIR_NAME)
        .join(APP_DATABASE_NAME)
}

/// 默认本地 IPC 端点（Windows 命名管道 / Unix socket）。
pub fn default_endpoint() -> String {
    let database = default_database_path();
    #[cfg(unix)]
    {
        database
            .parent()
            .map(|dir| dir.join("core.sock"))
            .unwrap_or_else(|| PathBuf::from("core.sock"))
            .to_string_lossy()
            .into_owned()
    }
    #[cfg(windows)]
    {
        let mut hasher = DefaultHasher::new();
        database.hash(&mut hasher);
        format!(r"\\.\pipe\opencreative-core-{:x}", hasher.finish())
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = database;
        String::new()
    }
}

impl CoreClient {
    /// 连接既有 Core；连接失败时拉起 `opencreative-core serve` 并等待就绪。
    pub async fn connect_or_launch(options: CoreLaunchOptions) -> Result<Self, ClientError> {
        let endpoint = options.endpoint.clone().unwrap_or_else(default_endpoint);
        let token = options.auth_token.clone().unwrap_or_else(generate_token);
        let client_id = options.client_id.clone().unwrap_or_else(generate_client_id);
        let client_options = CoreClientOptions::new(endpoint.clone(), token.clone(), client_id);
        if let Ok(client) = CoreClient::connect(client_options.clone()).await {
            return Ok(client);
        }
        if token.trim().is_empty() {
            return Err(ClientError::Launch("Core 认证 Token 不能为空".to_owned()));
        }
        let binary = resolve_core_binary(&options)?;
        let database = options
            .database
            .clone()
            .unwrap_or_else(default_database_path);
        let child = spawn_core(&binary, &database, &endpoint, &token, &options).await?;
        let client = CoreClient::new(client_options);
        client.set_launched(child).await;
        let timeout_ms = options.startup_timeout_ms.max(1);
        let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
        loop {
            if let Some(status) = client.launched_exit_status().await? {
                let _ = client.shutdown().await;
                return Err(ClientError::Launch(format!(
                    "Core 子进程提前退出（{status}）"
                )));
            }
            if client.ensure_connected().await.is_ok() {
                return Ok(client);
            }
            if tokio::time::Instant::now() >= deadline {
                let _ = client.shutdown().await;
                return Err(ClientError::Timeout(format!(
                    "超过 {timeout_ms}ms 未能连接 Core"
                )));
            }
            tokio::time::sleep(Duration::from_millis(STARTUP_POLL_INTERVAL_MS)).await;
        }
    }
}

fn resolve_core_binary(options: &CoreLaunchOptions) -> Result<PathBuf, ClientError> {
    if let Some(path) = &options.core_binary {
        if path.is_file() {
            return Ok(path.clone());
        }
        return Err(ClientError::Launch(format!(
            "指定的 Core 可执行文件不存在：{}",
            path.display()
        )));
    }
    if let Ok(raw) = std::env::var(ENV_CORE_BINARY) {
        let path = PathBuf::from(raw);
        if path.is_file() {
            return Ok(path);
        }
        return Err(ClientError::Launch(format!(
            "{ENV_CORE_BINARY} 指向的文件不存在：{}",
            path.display()
        )));
    }
    let current = std::env::current_exe()
        .map_err(|error| ClientError::Launch(format!("无法读取当前可执行文件：{error}")))?;
    let directory = current
        .parent()
        .ok_or_else(|| ClientError::Launch("当前可执行文件缺少父目录".to_owned()))?;
    let name = CORE_BINARY_NAME;
    let sibling = directory.join(name);
    if sibling.is_file() {
        Ok(sibling)
    } else {
        Err(ClientError::Launch(format!(
            "未找到 Core 可执行文件（同目录 {name} 或环境变量 {ENV_CORE_BINARY}）"
        )))
    }
}

async fn spawn_core(
    binary: &Path,
    database: &Path,
    endpoint: &str,
    token: &str,
    options: &CoreLaunchOptions,
) -> Result<tokio::process::Child, ClientError> {
    if let Some(parent) = database.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| ClientError::Launch(format!("创建数据目录失败：{error}")))?;
    }
    let mut command = Command::new(binary);
    command
        .arg("serve")
        .arg("--database")
        .arg(database)
        .arg("--endpoint")
        .arg(endpoint)
        .env(ENV_AUTH_TOKEN, token)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    if let Some(model) = &options.model {
        command.arg("--model").arg(model);
    }
    if let Some(base_url) = &options.base_url {
        command.arg("--base-url").arg(base_url);
    }
    command
        .spawn()
        .map_err(|error| ClientError::Launch(format!("无法启动 Core 子进程：{error}")))
}

fn generate_token() -> String {
    let a = uuid::Uuid::new_v4();
    let b = uuid::Uuid::new_v4();
    format!("{a}-{b}")
}

fn generate_client_id() -> String {
    format!("tui-{}", uuid::Uuid::new_v4())
}

fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let key = "USERPROFILE";
    #[cfg(not(windows))]
    let key = "HOME";
    std::env::var_os(key)
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
}
