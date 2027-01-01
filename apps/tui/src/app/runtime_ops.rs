//! 副作用执行共用辅助：失败上报与面板/队列/规则刷新。

use oc_client::CoreClient;
use oc_protocol::MemoryListParams;
use tokio::sync::mpsc;

use super::event::AppEvent;
use crate::i18n::Text;

/// 发送通用 RPC 失败事件。
pub(super) fn fail(
    tx: &mpsc::UnboundedSender<AppEvent>,
    context: Text,
    error: impl std::fmt::Display,
) {
    let _ = tx.send(AppEvent::RpcFailed {
        context,
        message: error.to_string(),
    });
}

/// 重新拉取 Inbox 队列并回送。
pub(super) async fn load_inbox(
    client: &CoreClient,
    session_id: &str,
    tx: &mpsc::UnboundedSender<AppEvent>,
) {
    match client.list_inbox(session_id).await {
        Ok(result) => {
            let _ = tx.send(AppEvent::InboxLoaded {
                items: result.items,
                paused: result.paused,
            });
        }
        Err(error) => fail(tx, Text::CtxLoadInbox, error),
    }
}

/// 重新拉取权限规则并回送。
pub(super) async fn load_rules(
    client: &CoreClient,
    session_id: &str,
    tx: &mpsc::UnboundedSender<AppEvent>,
) {
    match client
        .get_config(oc_protocol::config_keys::PERMISSION_RULES, Some(session_id))
        .await
    {
        Ok(resolved) => {
            let rules = resolved.value.as_array().cloned().unwrap_or_default();
            let _ = tx.send(AppEvent::PermissionRulesLoaded(rules));
        }
        Err(error) => fail(tx, Text::CtxLoadRules, error),
    }
}

/// 重新拉取会话面板数据。
pub(super) async fn reload_panels(
    client: &CoreClient,
    session_id: &str,
    tx: &mpsc::UnboundedSender<AppEvent>,
    include_static: bool,
) {
    let goal = client.get_goal(session_id).await.unwrap_or(None);
    if !include_static {
        let _ = tx.send(AppEvent::GoalRefreshed(goal));
        return;
    }
    let todos = client.list_todos(session_id).await.unwrap_or_default();
    let tasks = client
        .list_tasks(session_id, None)
        .await
        .unwrap_or_default();
    let crons = client.list_crons(session_id).await.unwrap_or_default();
    let background = client.list_background(session_id).await.unwrap_or_default();
    let _ = tx.send(AppEvent::PanelsLoaded {
        todos,
        tasks,
        goal,
        crons,
        background,
    });
}

/// 拉取目录数据（长期记忆与事件触发规则）。
///
/// 目录计数只用于状态栏提示，Core 暂不可用时静默降级为空集合，
/// 避免为非关键数据刷屏错误提示。
pub(super) async fn load_catalog(
    client: &CoreClient,
    session_id: &str,
    tx: &mpsc::UnboundedSender<AppEvent>,
) {
    let memories = client
        .list_memories(MemoryListParams {
            scope: None,
            scope_id: None,
            kind: None,
            limit: None,
        })
        .await
        .unwrap_or_default();
    let triggers = client
        .list_event_triggers(session_id)
        .await
        .unwrap_or_default();
    let _ = tx.send(AppEvent::CatalogLoaded { memories, triggers });
}
