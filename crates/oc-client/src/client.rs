//! 类型化 Core 客户端：连接管理、自动重连与通用 RPC 调用。
//!
//! 所有连接访问经内部 `tokio::sync::Mutex` 串行化；连接关闭（读线程退出）时
//! 下一次调用自动重建连接并重新 `initialize`，调用方只看到一次透明重试。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use oc_protocol::methods;
use tokio::process::Child;
use tokio::sync::Mutex;

use crate::error::ClientError;
use crate::transport::LocalClient;

/// 默认客户端名称。
pub const DEFAULT_CLIENT_NAME: &str = "opencreative-client";
/// 默认客户端版本。
const CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 创建 [`CoreClient`] 所需的连接选项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreClientOptions {
    /// 本地 IPC 端点。
    pub endpoint: String,
    /// 认证 Token（仅内存保存，不写入日志）。
    pub auth_token: String,
    /// 稳定的客户端标识（controller 租约归属）。
    pub client_id: String,
    /// 客户端名称（握手上报）。
    pub client_name: String,
    /// 客户端版本（握手上报）。
    pub client_version: String,
}

impl CoreClientOptions {
    /// 使用默认名称与版本构造连接选项。
    pub fn new(
        endpoint: impl Into<String>,
        auth_token: impl Into<String>,
        client_id: impl Into<String>,
    ) -> Self {
        Self {
            endpoint: endpoint.into(),
            auth_token: auth_token.into(),
            client_id: client_id.into(),
            client_name: DEFAULT_CLIENT_NAME.to_owned(),
            client_version: CLIENT_VERSION.to_owned(),
        }
    }

    /// 覆盖客户端名称与版本。
    pub fn with_client_info(mut self, name: impl Into<String>, version: impl Into<String>) -> Self {
        self.client_name = name.into();
        self.client_version = version.into();
        self
    }
}

/// Core 客户端句柄；克隆共享同一连接与自启 Core 子进程。
#[derive(Clone)]
pub struct CoreClient {
    inner: Arc<CoreClientInner>,
}

struct CoreClientInner {
    options: CoreClientOptions,
    connection: Mutex<Option<LocalClient>>,
    launched: Mutex<Option<Child>>,
    closed: AtomicBool,
}

impl Drop for CoreClientInner {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.launched.try_lock()
            && let Some(child) = guard.as_mut()
        {
            let _ = child.start_kill();
        }
    }
}

impl CoreClient {
    /// 创建一个尚未连接的客户端句柄。
    pub fn new(options: CoreClientOptions) -> Self {
        Self {
            inner: Arc::new(CoreClientInner {
                options,
                connection: Mutex::new(None),
                launched: Mutex::new(None),
                closed: AtomicBool::new(false),
            }),
        }
    }

    /// 创建并连接 Core 客户端（完成 `initialize` 握手）。
    pub async fn connect(options: CoreClientOptions) -> Result<Self, ClientError> {
        let client = Self::new(options);
        client.ensure_connected().await?;
        Ok(client)
    }

    /// 挂载由本客户端托管的 Core 子进程（析构时终止）。
    pub(crate) async fn set_launched(&self, child: Child) {
        *self.inner.launched.lock().await = Some(child);
    }

    /// 检查托管的 Core 子进程是否已退出；退出时返回状态摘要。
    pub(crate) async fn launched_exit_status(&self) -> Result<Option<String>, ClientError> {
        let mut guard = self.inner.launched.lock().await;
        if let Some(child) = guard.as_mut()
            && let Some(status) = child.try_wait()?
        {
            return Ok(Some(status.to_string()));
        }
        Ok(None)
    }

    /// 客户端标识（controller 租约归属）。
    pub fn client_id(&self) -> &str {
        &self.inner.options.client_id
    }

    /// 当前连接端点。
    pub fn endpoint(&self) -> &str {
        &self.inner.options.endpoint
    }

    /// 确保当前连接已建立并完成握手；连接已关闭时重建连接。
    pub async fn ensure_connected(&self) -> Result<(), ClientError> {
        let mut guard = self.inner.connection.lock().await;
        self.connect_locked(&mut guard).await
    }

    async fn connect_locked(&self, slot: &mut Option<LocalClient>) -> Result<(), ClientError> {
        if let Some(transport) = slot.as_ref()
            && !transport.is_closed()
        {
            return Ok(());
        }
        *slot = None;
        let transport = LocalClient::connect(&self.inner.options.endpoint).await?;
        transport
            .initialize(
                &self.inner.options.client_name,
                &self.inner.options.client_version,
                &self.inner.options.auth_token,
            )
            .await?;
        *slot = Some(transport);
        Ok(())
    }

    /// 发送类型化 RPC 请求；连接在响应前关闭时自动重连并重试一次。
    pub async fn call<T: serde::de::DeserializeOwned, P: serde::Serialize>(
        &self,
        method: &str,
        params: &P,
    ) -> Result<T, ClientError> {
        for attempt in 0..2 {
            let mut guard = self.inner.connection.lock().await;
            self.connect_locked(&mut guard).await?;
            let Some(transport) = guard.as_ref() else {
                return Err(ClientError::ConnectionClosed);
            };
            match transport.call::<T, P>(method, params).await {
                Err(ClientError::ConnectionClosed) if attempt == 0 => {
                    *guard = None;
                }
                other => return other,
            }
        }
        Err(ClientError::ConnectionClosed)
    }

    /// 订阅事件并在同一连接上取得通知接收器；连接重建时重试一次。
    pub(crate) async fn subscribe_with_receiver(
        &self,
        session_id: &str,
        after_seq: u64,
    ) -> Result<tokio::sync::broadcast::Receiver<oc_protocol::RpcNotification>, ClientError> {
        let params = oc_protocol::EventSubscribeParams {
            session_id: session_id.to_owned(),
            after_seq,
        };
        for attempt in 0..2 {
            let mut guard = self.inner.connection.lock().await;
            self.connect_locked(&mut guard).await?;
            let Some(transport) = guard.as_ref() else {
                return Err(ClientError::ConnectionClosed);
            };
            let receiver = transport.subscribe_notifications();
            match transport
                .call::<oc_protocol::EventSubscribeResult, _>(methods::EVENT_SUBSCRIBE, &params)
                .await
            {
                Ok(_) => return Ok(receiver),
                Err(ClientError::ConnectionClosed) if attempt == 0 => {
                    *guard = None;
                }
                Err(error) => return Err(error),
            }
        }
        Err(ClientError::ConnectionClosed)
    }

    /// 显式关闭客户端：断开连接并终止自启 Core 子进程（若由本客户端启动）。
    pub async fn shutdown(&self) -> Result<(), ClientError> {
        self.inner.closed.store(true, Ordering::Release);
        *self.inner.connection.lock().await = None;
        if let Some(mut child) = self.inner.launched.lock().await.take() {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
        Ok(())
    }

    /// 是否已显式关闭。
    pub fn is_closed(&self) -> bool {
        self.inner.closed.load(Ordering::Acquire)
    }
}
