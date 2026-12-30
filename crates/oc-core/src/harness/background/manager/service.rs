//! 默认后台任务管理器：SQLite 持久化 + 内存运行态 + 完成回灌编排。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use crate::domain::repositories::BackgroundTaskRepository;
use crate::harness::clock::Clock;
use crate::harness::execution::{ExecutionEnvironment, StreamingProcess};
use crate::harness::settings::SettingsProvider;

use super::super::buffer::OutputBuffer;
use super::super::error::BackgroundError;
use super::super::ports::{BackgroundCompletionSink, BackgroundFuture, BackgroundTaskManager};
use super::super::types::{
    BackgroundCompletion, BackgroundOutput, BackgroundStartRequest, BackgroundStatus,
    BackgroundTaskSnapshot,
};
use super::entry::TaskEntry;
use super::monitor::{MonitorParts, spawn_monitor};
use super::process::{
    display_command, launch_process, map_store_error, persisted_output, spawn_reader,
};

/// 默认后台任务管理器：SQLite 持久化 + 内存运行态 + 完成回灌。
pub struct DefaultBackgroundTaskManager {
    repository: Arc<dyn BackgroundTaskRepository>,
    settings: Arc<dyn SettingsProvider>,
    clock: Arc<dyn Clock>,
    completion: Option<Arc<dyn BackgroundCompletionSink>>,
    tasks: Arc<Mutex<BTreeMap<String, TaskEntry>>>,
    /// 串行化“检查并发槽位 + 启动 + 登记”，避免并发启动突破上限。
    start_guard: tokio::sync::Mutex<()>,
}

impl DefaultBackgroundTaskManager {
    /// 创建管理器：仓储用于持久化，`completion` 为空时不自动回灌。
    pub fn new(
        repository: Arc<dyn BackgroundTaskRepository>,
        settings: Arc<dyn SettingsProvider>,
        clock: Arc<dyn Clock>,
        completion: Option<Arc<dyn BackgroundCompletionSink>>,
    ) -> Self {
        Self {
            repository,
            settings,
            clock,
            completion,
            tasks: Arc::new(Mutex::new(BTreeMap::new())),
            start_guard: tokio::sync::Mutex::new(()),
        }
    }

    fn lock_tasks(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, TaskEntry>> {
        self.tasks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ensure_slot(&self) -> Result<(), BackgroundError> {
        let max_concurrent = self.settings.snapshot().background.max_concurrent.max(1);
        let active = self
            .lock_tasks()
            .values()
            .filter(|entry| !entry.status.is_terminal())
            .count();
        if active >= max_concurrent {
            return Err(BackgroundError::ConcurrencyLimit(max_concurrent));
        }
        Ok(())
    }

    fn register(
        &self,
        snapshot: BackgroundTaskSnapshot,
        mut process: StreamingProcess,
    ) -> BackgroundTaskSnapshot {
        let max_output_bytes = self.settings.snapshot().background.max_output_bytes.max(1);
        let buffer = Arc::new(Mutex::new(OutputBuffer::new(max_output_bytes)));
        let (change_tx, _) = watch::channel(0_u64);
        let (kill_tx, kill_rx) = watch::channel(false);
        let stdout = process
            .take_stdout()
            .map(|reader| spawn_reader(reader, Arc::clone(&buffer), change_tx.clone()));
        let stderr = process
            .take_stderr()
            .map(|reader| spawn_reader(reader, Arc::clone(&buffer), change_tx.clone()));
        let entry = TaskEntry::new(&snapshot, buffer, change_tx.clone(), kill_tx);
        let registered = entry.base_snapshot(&snapshot.id, 0, false);
        self.lock_tasks().insert(snapshot.id.clone(), entry);
        spawn_monitor(MonitorParts {
            tasks: Arc::clone(&self.tasks),
            repository: Arc::clone(&self.repository),
            completion: self.completion.clone(),
            settings: Arc::clone(&self.settings),
            clock: Arc::clone(&self.clock),
            id: snapshot.id,
            process,
            stdout,
            stderr,
            change_tx,
            kill_rx,
        });
        registered
    }

    fn output_live(&self, id: &str, offset: u64) -> Option<BackgroundOutput> {
        let tasks = self.lock_tasks();
        let entry = tasks.get(id)?;
        let (content, next_offset, lost_prefix) = entry
            .buffer
            .lock()
            .map(|buffer| buffer.read_from(offset))
            .unwrap_or_default();
        Some(BackgroundOutput {
            snapshot: entry.snapshot(id),
            content,
            next_offset,
            lost_prefix,
        })
    }

    fn live_change_receiver(&self, id: &str) -> Option<watch::Receiver<u64>> {
        let tasks = self.lock_tasks();
        tasks.get(id).map(|entry| entry.change_tx.subscribe())
    }
}

impl BackgroundTaskManager for DefaultBackgroundTaskManager {
    fn start(
        &self,
        environment: Arc<dyn ExecutionEnvironment>,
        request: BackgroundStartRequest,
    ) -> BackgroundFuture<'_, Result<BackgroundTaskSnapshot, BackgroundError>> {
        Box::pin(async move {
            if request.program.trim().is_empty() {
                return Err(BackgroundError::EmptyProgram);
            }
            let _guard = self.start_guard.lock().await;
            self.ensure_slot()?;
            let command = display_command(&request.program, &request.args);
            let mut process = launch_process(environment, &request).await?;
            let id = uuid::Uuid::new_v4().to_string();
            let snapshot = BackgroundTaskSnapshot {
                id: id.clone(),
                session_id: request.session_id,
                command,
                status: BackgroundStatus::Running,
                exit_code: None,
                started_at_ms: self.clock.now_ms(),
                finished_at_ms: None,
                total_bytes: 0,
                output_truncated: false,
            };
            if let Err(error) = self.repository.insert_running(&snapshot).await {
                let _ = process.terminate();
                return Err(BackgroundError::Store(error.to_string()));
            }
            Ok(self.register(snapshot, process))
        })
    }

    fn list(
        &self,
        session_id: &str,
    ) -> BackgroundFuture<'_, Result<Vec<BackgroundTaskSnapshot>, BackgroundError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let persisted = self
                .repository
                .list_by_session(&session_id)
                .await
                .map_err(map_store_error)?;
            let mut merged: BTreeMap<String, BackgroundTaskSnapshot> = persisted
                .into_iter()
                .map(|record| (record.snapshot.id.clone(), record.snapshot))
                .collect();
            {
                let tasks = self.lock_tasks();
                for (id, entry) in tasks
                    .iter()
                    .filter(|(_, entry)| entry.session_id == session_id)
                {
                    merged.insert(id.clone(), entry.snapshot(id));
                }
            }
            let mut snapshots: Vec<BackgroundTaskSnapshot> = merged.into_values().collect();
            snapshots.sort_by(|left, right| {
                left.started_at_ms
                    .cmp(&right.started_at_ms)
                    .then_with(|| left.id.cmp(&right.id))
            });
            Ok(snapshots)
        })
    }

    fn output(
        &self,
        id: &str,
        offset: u64,
    ) -> BackgroundFuture<'_, Result<Option<BackgroundOutput>, BackgroundError>> {
        let id = id.to_owned();
        Box::pin(async move {
            if let Some(output) = self.output_live(&id, offset) {
                return Ok(Some(output));
            }
            let Some(record) = self.repository.get(&id).await.map_err(map_store_error)? else {
                return Ok(None);
            };
            Ok(Some(persisted_output(record, offset)))
        })
    }

    fn wait_output(
        &self,
        id: &str,
        offset: u64,
        wait_ms: u64,
    ) -> BackgroundFuture<'_, Result<Option<BackgroundOutput>, BackgroundError>> {
        let id = id.to_owned();
        Box::pin(async move {
            let Some(mut change_rx) = self.live_change_receiver(&id) else {
                let Some(record) = self.repository.get(&id).await.map_err(map_store_error)? else {
                    return Ok(None);
                };
                return Ok(Some(persisted_output(record, offset)));
            };
            let deadline = Instant::now() + Duration::from_millis(wait_ms);
            loop {
                let Some(output) = self.output_live(&id, offset) else {
                    return Ok(None);
                };
                if wait_ms == 0
                    || output.next_offset != offset
                    || output.snapshot.status.is_terminal()
                {
                    return Ok(Some(output));
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Ok(Some(output));
                }
                // watch 版本在检查之后变化时 changed() 立即返回；超时则回读最新快照。
                if tokio::time::timeout(remaining, change_rx.changed())
                    .await
                    .is_err()
                {
                    return Ok(self.output_live(&id, offset));
                }
            }
        })
    }

    fn wait_terminal(
        &self,
        id: &str,
        wait_ms: u64,
    ) -> BackgroundFuture<'_, Result<Option<BackgroundTaskSnapshot>, BackgroundError>> {
        let id = id.to_owned();
        Box::pin(async move {
            let Some(mut change_rx) = self.live_change_receiver(&id) else {
                let Some(record) = self.repository.get(&id).await.map_err(map_store_error)? else {
                    return Ok(None);
                };
                return Ok(Some(record.snapshot));
            };
            let deadline = Instant::now() + Duration::from_millis(wait_ms);
            loop {
                let Some(snapshot) = self.output_live(&id, 0).map(|output| output.snapshot) else {
                    return Ok(None);
                };
                if wait_ms == 0 || snapshot.status.is_terminal() {
                    return Ok(Some(snapshot));
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Ok(Some(snapshot));
                }
                if tokio::time::timeout(remaining, change_rx.changed())
                    .await
                    .is_err()
                {
                    return Ok(self.output_live(&id, 0).map(|output| output.snapshot));
                }
            }
        })
    }

    fn kill(&self, id: &str) -> bool {
        let mut tasks = self.lock_tasks();
        let Some(entry) = tasks.get_mut(id) else {
            return false;
        };
        if entry.status.is_terminal() || entry.kill_requested {
            return false;
        }
        entry.kill_requested = true;
        entry.kill_tx.send_replace(true);
        true
    }

    fn recover_interrupted(&self) -> BackgroundFuture<'_, Result<u64, BackgroundError>> {
        Box::pin(async move {
            self.repository
                .mark_running_interrupted(self.clock.now_ms())
                .await
                .map_err(map_store_error)
        })
    }

    fn deliver_pending(&self, limit: u32) -> BackgroundFuture<'_, Result<u64, BackgroundError>> {
        Box::pin(async move {
            if !self.settings.snapshot().background.auto_deliver {
                return Ok(0);
            }
            let Some(sink) = self.completion.clone() else {
                return Ok(0);
            };
            let records = self
                .repository
                .list_undelivered_terminal(limit)
                .await
                .map_err(map_store_error)?;
            let mut delivered = 0_u64;
            for record in records {
                let completion = BackgroundCompletion {
                    snapshot: record.snapshot.clone(),
                    output: String::from_utf8_lossy(record.output.as_deref().unwrap_or(&[]))
                        .into_owned(),
                };
                match sink.on_completed(completion).await {
                    Ok(()) => {
                        self.repository
                            .mark_delivered(&record.snapshot.id, self.clock.now_ms())
                            .await
                            .map_err(map_store_error)?;
                        delivered = delivered.saturating_add(1);
                    }
                    Err(error) => {
                        tracing::warn!(error = %error, task_id = %record.snapshot.id, "后台任务补投失败");
                    }
                }
            }
            Ok(delivered)
        })
    }
}
