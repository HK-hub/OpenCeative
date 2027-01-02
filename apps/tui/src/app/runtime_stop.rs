//! `/stop` 任务快照查询：从 Core 读取本会话运行中的后台任务与终端。

use oc_client::CoreClient;
use tokio::sync::mpsc;

use super::event::AppEvent;
use super::runtime_ops::fail;
use crate::i18n::Text;

/// 查询并回送可确认终止的任务标识；任一查询失败都按错误提示处理。
pub(super) async fn prepare(
    client: &CoreClient,
    session_id: &str,
    tx: &mpsc::UnboundedSender<AppEvent>,
) {
    let background = match client.list_background(session_id).await {
        Ok(tasks) => tasks
            .into_iter()
            .filter(|task| task.status == super::panels::BACKGROUND_RUNNING)
            .map(|task| task.id)
            .collect(),
        Err(error) => {
            fail(tx, Text::CtxLoadInfo, error);
            return;
        }
    };
    let terminal = match client.list_terminals(Some(session_id)).await {
        Ok(sessions) => sessions
            .into_iter()
            .filter(|session| session.status == super::terminal::TERMINAL_RUNNING)
            .map(|session| session.id)
            .collect(),
        Err(error) => {
            fail(tx, Text::CtxLoadInfo, error);
            return;
        }
    };
    let _ = tx.send(AppEvent::StopTasksReady {
        session_id: session_id.to_owned(),
        background_ids: background,
        terminal_ids: terminal,
    });
}
