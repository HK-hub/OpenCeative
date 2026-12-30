//! 后台任务监视循环：退出/终止判定、输出排空、终态持久化与完成回灌。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::domain::repositories::BackgroundTaskRepository;
use crate::harness::clock::Clock;
use crate::harness::execution::StreamingProcess;
use crate::harness::settings::SettingsProvider;

use super::super::ports::BackgroundCompletionSink;
use super::super::types::{BackgroundCompletion, BackgroundTaskFinish, BackgroundTaskSnapshot};
use super::OUTPUT_DRAIN_GRACE;
use super::entry::{TaskEntry, finalize_entry};
use super::process::{drain_reader, wait_for_exit};

/// 启动监视任务所需的全部依赖。
pub(super) struct MonitorParts {
    pub(super) tasks: Arc<Mutex<BTreeMap<String, TaskEntry>>>,
    pub(super) repository: Arc<dyn BackgroundTaskRepository>,
    pub(super) completion: Option<Arc<dyn BackgroundCompletionSink>>,
    pub(super) settings: Arc<dyn SettingsProvider>,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) id: String,
    pub(super) process: StreamingProcess,
    pub(super) stdout: Option<JoinHandle<()>>,
    pub(super) stderr: Option<JoinHandle<()>>,
    pub(super) change_tx: watch::Sender<u64>,
    pub(super) kill_rx: watch::Receiver<bool>,
}

/// 派生监视任务：进程退出/终止后收敛终态、写回 SQLite 并按设置触发完成回灌。
pub(super) fn spawn_monitor(parts: MonitorParts) {
    tokio::spawn(async move {
        let MonitorParts {
            tasks,
            repository,
            completion,
            settings,
            clock,
            id,
            mut process,
            mut stdout,
            mut stderr,
            change_tx,
            mut kill_rx,
        } = parts;
        let outcome = wait_for_exit(&mut process, &mut kill_rx).await;
        let deadline = Instant::now() + OUTPUT_DRAIN_GRACE;
        drain_reader(&mut stdout, deadline).await;
        drain_reader(&mut stderr, deadline).await;
        let finished_at_ms = clock.now_ms();
        let final_state = finalize_entry(&tasks, &id, &outcome, finished_at_ms);
        change_tx.send_modify(|version| *version = version.wrapping_add(1));
        let Some((snapshot, output_bytes)) = final_state else {
            return;
        };
        let finish = BackgroundTaskFinish {
            id: id.clone(),
            status: outcome.status,
            exit_code: outcome.exit_code,
            finished_at_ms,
            total_bytes: snapshot.total_bytes,
            output_truncated: snapshot.output_truncated,
            output: Some(output_bytes.clone()),
        };
        persist_terminal(&repository, &id, &finish).await;
        maybe_deliver(
            completion,
            &settings,
            &repository,
            clock.now_ms(),
            snapshot,
            &output_bytes,
        )
        .await;
    });
}

async fn persist_terminal(
    repository: &Arc<dyn BackgroundTaskRepository>,
    id: &str,
    finish: &BackgroundTaskFinish,
) {
    if let Err(error) = repository.finish(finish).await {
        tracing::warn!(error = %error, task_id = %id, "后台任务终态持久化失败");
    }
}

async fn maybe_deliver(
    completion: Option<Arc<dyn BackgroundCompletionSink>>,
    settings: &Arc<dyn SettingsProvider>,
    repository: &Arc<dyn BackgroundTaskRepository>,
    now_ms: u64,
    snapshot: BackgroundTaskSnapshot,
    output_bytes: &[u8],
) {
    if !settings.snapshot().background.auto_deliver {
        return;
    }
    let Some(sink) = completion else {
        return;
    };
    let task_id = snapshot.id.clone();
    let completion = BackgroundCompletion {
        snapshot,
        output: String::from_utf8_lossy(output_bytes).into_owned(),
    };
    match sink.on_completed(completion).await {
        Ok(()) => {
            if let Err(error) = repository.mark_delivered(&task_id, now_ms).await {
                tracing::warn!(error = %error, "后台任务送达标记写入失败");
            }
        }
        Err(error) => {
            tracing::warn!(error = %error, "后台任务完成回灌失败，保留待重启补投");
        }
    }
}
