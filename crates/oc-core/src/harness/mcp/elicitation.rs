//! MCP Elicitation 交互代理：挂起服务端请求，等待客户端通过 RPC 作答。
//!
//! 服务端请求内容属于不可信输入；代理只负责等待与超时降级（超时一律
//! Decline），不执行任何外部动作。等待使用 oneshot，不持锁跨 `.await`。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use crate::harness::clock::Clock;

use super::server_requests::{McpElicitationAction, McpElicitationRequest, McpElicitationResponse};

/// 挂起中的 Elicitation 描述（供 RPC 列表展示）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PendingElicitation {
    /// 请求标识。
    pub id: String,
    /// 展示给用户的提示。
    pub message: String,
    /// 表单 schema。
    pub schema: Option<serde_json::Value>,
    /// URL 模式地址。
    pub url: Option<String>,
    /// 创建时间（UTC Unix 毫秒）。
    pub created_at_ms: u64,
    /// 过期时间（UTC Unix 毫秒）。
    pub expires_at_ms: u64,
}

struct PendingEntry {
    request: McpElicitationRequest,
    created_at_ms: u64,
    expires_at_ms: u64,
    sender: oneshot::Sender<McpElicitationResponse>,
}

/// Elicitation 交互代理：默认超时 5 分钟，超时或客户端取消返回 Decline。
pub struct McpElicitationBroker {
    pending: Mutex<HashMap<String, PendingEntry>>,
    clock: Arc<dyn Clock>,
    timeout_ms: u64,
}

impl McpElicitationBroker {
    /// 使用时钟与等待超时创建代理。
    pub fn new(clock: Arc<dyn Clock>, timeout_ms: u64) -> Self {
        Self {
            pending: Mutex::new(HashMap::new()),
            clock,
            timeout_ms: timeout_ms.max(1),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, PendingEntry>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 挂起一个服务端 Elicitation 请求并等待客户端作答或超时。
    pub async fn request(&self, request: McpElicitationRequest) -> McpElicitationResponse {
        let id = uuid::Uuid::new_v4().to_string();
        let now = self.clock.now_ms();
        let expires_at_ms = now.saturating_add(self.timeout_ms);
        let (sender, receiver) = oneshot::channel();
        self.lock().insert(
            id.clone(),
            PendingEntry {
                request,
                created_at_ms: now,
                expires_at_ms,
                sender,
            },
        );
        let wait = Duration::from_millis(self.timeout_ms);
        match tokio::time::timeout(wait, receiver).await {
            Ok(Ok(response)) => response,
            Ok(Err(_)) | Err(_) => {
                self.lock().remove(&id);
                decline()
            }
        }
    }

    /// 列出全部挂起请求（自动清理已过期项）。
    pub fn list(&self) -> Vec<PendingElicitation> {
        let now = self.clock.now_ms();
        let mut guard = self.lock();
        let expired: Vec<String> = guard
            .iter()
            .filter(|(_, entry)| entry.expires_at_ms <= now)
            .map(|(id, _)| id.clone())
            .collect();
        for id in expired {
            if let Some(entry) = guard.remove(&id) {
                let _ = entry.sender.send(decline());
            }
        }
        let mut pending: Vec<PendingElicitation> = guard
            .iter()
            .map(|(id, entry)| PendingElicitation {
                id: id.clone(),
                message: entry.request.message.clone(),
                schema: entry.request.schema.clone(),
                url: entry.request.url.clone(),
                created_at_ms: entry.created_at_ms,
                expires_at_ms: entry.expires_at_ms,
            })
            .collect();
        pending.sort_by(|left, right| {
            left.created_at_ms
                .cmp(&right.created_at_ms)
                .then_with(|| left.id.cmp(&right.id))
        });
        pending
    }

    /// 客户端作答；未知或已过期请求返回 `false`。
    pub fn respond(&self, id: &str, response: McpElicitationResponse) -> bool {
        let Some(entry) = self.lock().remove(id) else {
            return false;
        };
        entry.sender.send(response).is_ok()
    }
}

fn decline() -> McpElicitationResponse {
    McpElicitationResponse {
        action: McpElicitationAction::Decline,
        content: None,
    }
}
