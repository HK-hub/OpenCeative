//! 2026-07-28 `subscriptions/listen` 后台监听：断流退避重开与补偿失效。

use std::sync::Arc;
use std::time::Duration;

use rmcp::model::{ServerNotification, SubscriptionFilter};
use rmcp::service::{Peer, RoleClient, ServiceError};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::harness::mcp::constants::{
    MCP_SUBSCRIPTION_RETRY_MAX_MS, MCP_SUBSCRIPTION_RETRY_MIN_MS,
};
use crate::harness::mcp::{McpCatalogChangeSink, McpCatalogKind, McpServerCapabilities};

/// 按服务器能力构造 2026-07-28 订阅过滤器；无任何 listChanged 能力时返回 `None`。
pub(super) fn subscription_filter(
    capabilities: &McpServerCapabilities,
) -> Option<SubscriptionFilter> {
    if !capabilities.any_list_changed() {
        return None;
    }
    let mut builder = SubscriptionFilter::builder();
    if capabilities.tools_list_changed {
        builder = builder.tools_list_changed();
    }
    if capabilities.resources_list_changed {
        builder = builder.resources_list_changed();
    }
    if capabilities.prompts_list_changed {
        builder = builder.prompts_list_changed();
    }
    Some(builder.build())
}

/// 启动后台订阅任务；会话关闭时由取消信号终止。
pub(super) fn spawn_catalog_subscription(
    peer: Peer<RoleClient>,
    changes: Arc<dyn McpCatalogChangeSink>,
    filter: SubscriptionFilter,
    timeout_ms: u64,
    cancel: watch::Receiver<bool>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        run_subscription_loop(peer, changes, filter, timeout_ms, cancel).await;
    })
}

async fn run_subscription_loop(
    peer: Peer<RoleClient>,
    changes: Arc<dyn McpCatalogChangeSink>,
    filter: SubscriptionFilter,
    timeout_ms: u64,
    mut cancel: watch::Receiver<bool>,
) {
    let mut backoff_ms = MCP_SUBSCRIPTION_RETRY_MIN_MS;
    let mut opened_before = false;
    loop {
        if *cancel.borrow() {
            return;
        }
        let opened = tokio::select! {
            _ = cancel.changed() => return,
            result = tokio::time::timeout(
                Duration::from_millis(timeout_ms),
                peer.listen(filter.clone()),
            ) => result,
        };
        let mut subscription = match opened {
            Ok(Ok(subscription)) => subscription,
            Ok(Err(error)) if is_refusal(&error) => {
                tracing::debug!(error = %error, "MCP 服务器拒绝 subscriptions/listen，停止重试");
                return;
            }
            other => {
                tracing::debug!(error = ?other.err(), "MCP 订阅流打开失败，稍后重试");
                if !sleep_or_cancel(&mut cancel, backoff_ms).await {
                    return;
                }
                backoff_ms = (backoff_ms * 2).min(MCP_SUBSCRIPTION_RETRY_MAX_MS);
                continue;
            }
        };
        backoff_ms = MCP_SUBSCRIPTION_RETRY_MIN_MS;
        if opened_before {
            invalidate_all(&changes);
        }
        opened_before = true;
        if !consume_subscription(&mut subscription, &changes, &mut cancel).await {
            return;
        }
        if !sleep_or_cancel(&mut cancel, backoff_ms).await {
            return;
        }
        backoff_ms = (backoff_ms * 2).min(MCP_SUBSCRIPTION_RETRY_MAX_MS);
    }
}

async fn consume_subscription(
    subscription: &mut rmcp::service::Subscription,
    changes: &Arc<dyn McpCatalogChangeSink>,
    cancel: &mut watch::Receiver<bool>,
) -> bool {
    loop {
        tokio::select! {
            _ = cancel.changed() => {
                let _ = subscription.cancel().await;
                return false;
            }
            item = subscription.next() => match item {
                Ok(Some(notification)) => forward_notification(changes, &notification),
                Ok(None) => return true,
                Err(error) => {
                    if is_refusal(&error) {
                        return false;
                    }
                    tracing::debug!(error = %error, "MCP 订阅流读取失败，准备重开");
                    return true;
                }
            }
        }
    }
}

fn forward_notification(
    changes: &Arc<dyn McpCatalogChangeSink>,
    notification: &ServerNotification,
) {
    match notification {
        ServerNotification::ToolListChangedNotification(_) => {
            changes.catalog_changed(McpCatalogKind::Tools)
        }
        ServerNotification::ResourceListChangedNotification(_) => {
            changes.catalog_changed(McpCatalogKind::Resources)
        }
        ServerNotification::PromptListChangedNotification(_) => {
            changes.catalog_changed(McpCatalogKind::Prompts)
        }
        _ => {}
    }
}

fn invalidate_all(changes: &Arc<dyn McpCatalogChangeSink>) {
    changes.catalog_changed(McpCatalogKind::Tools);
    changes.catalog_changed(McpCatalogKind::Resources);
    changes.catalog_changed(McpCatalogKind::Prompts);
}

fn is_refusal(error: &ServiceError) -> bool {
    matches!(error, ServiceError::McpError(data) if data.code.0 == -32_601)
}

async fn sleep_or_cancel(cancel: &mut watch::Receiver<bool>, ms: u64) -> bool {
    tokio::select! {
        _ = cancel.changed() => false,
        _ = tokio::time::sleep(Duration::from_millis(ms)) => true,
    }
}
