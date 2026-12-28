//! 内存后台任务管理器：经执行环境流式启动子进程，有界输出环 + 变更通知。
//!
//! 每个任务由三个协作任务组成：stdout/stderr 两个读取任务把输出写入有界环形缓冲
//! 并递增 `watch` 版本；一个监视任务等待进程退出或被终止、排空残余输出并写回终态。
//! 所有共享状态只在短临界区内访问 `std::sync::Mutex`，禁止跨 `.await` 持锁。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::harness::clock::{Clock, SystemClock};
use crate::harness::execution::{
    ExecutionEnvironment, ExecutionEnvironmentError, ExecutionMode, ExecutionRequest,
    StreamingProcess,
};

use super::buffer::OutputBuffer;
use super::error::BackgroundError;
use super::ports::{BackgroundFuture, BackgroundTaskManager};
use super::settings::BackgroundSettings;
use super::types::{
    BackgroundOutput, BackgroundStartRequest, BackgroundStatus, BackgroundTaskSnapshot,
};

const POLL_INTERVAL: Duration = Duration::from_millis(25);
const READ_CHUNK_BYTES: usize = 4 * 1024;
/// 进程退出后等待读取任务排空残余输出的上限；超时后中止读取，
/// 避免后代进程继承管道导致监视任务永久挂起（对齐 Codex 的有界排空策略）。
const OUTPUT_DRAIN_GRACE: Duration = Duration::from_millis(500);
/// 流式后台任务不捕获全量输出，pipe 模式忽略该字段。
const STREAMING_CAPTURE_BYTES: usize = 0;

struct TaskEntry {
    session_id: String,
    command: String,
    status: BackgroundStatus,
    exit_code: Option<i32>,
    started_at_ms: u64,
    finished_at_ms: Option<u64>,
    buffer: Arc<Mutex<OutputBuffer>>,
    /// 输出或状态变化时递增版本，用于唤醒 `wait_output`。
    change_tx: watch::Sender<u64>,
    /// 终止信号：`true` 表示请求 kill。
    kill_tx: watch::Sender<bool>,
    kill_requested: bool,
}

impl TaskEntry {
    fn snapshot(&self, id: &str) -> BackgroundTaskSnapshot {
        let (total_bytes, output_truncated) = self
            .buffer
            .lock()
            .map(|buffer| (buffer.total(), buffer.truncated()))
            .unwrap_or((0, false));
        BackgroundTaskSnapshot {
            id: id.to_owned(),
            session_id: self.session_id.clone(),
            command: self.command.clone(),
            status: self.status,
            exit_code: self.exit_code,
            started_at_ms: self.started_at_ms,
            finished_at_ms: self.finished_at_ms,
            total_bytes,
            output_truncated,
        }
    }
}

/// 内存后台任务管理器。
pub struct InMemoryBackgroundTaskManager {
    tasks: Arc<Mutex<BTreeMap<String, TaskEntry>>>,
    settings: BackgroundSettings,
    /// 串行化“检查并发槽位 + 启动 + 登记”，避免并发启动突破上限。
    start_guard: tokio::sync::Mutex<()>,
}

impl InMemoryBackgroundTaskManager {
    /// 以配置（输出上限、并发上限、等待上限）创建管理器。
    pub fn new(settings: BackgroundSettings) -> Self {
        Self {
            tasks: Arc::new(Mutex::new(BTreeMap::new())),
            settings: BackgroundSettings {
                max_output_bytes: settings.max_output_bytes.max(1),
                max_concurrent: settings.max_concurrent.max(1),
                max_wait_ms: settings.max_wait_ms,
            },
            start_guard: tokio::sync::Mutex::new(()),
        }
    }

    fn lock_tasks(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, TaskEntry>> {
        self.tasks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ensure_slot(&self) -> Result<(), BackgroundError> {
        let active = self
            .lock_tasks()
            .values()
            .filter(|entry| !entry.status.is_terminal())
            .count();
        if active >= self.settings.max_concurrent {
            return Err(BackgroundError::ConcurrencyLimit(
                self.settings.max_concurrent,
            ));
        }
        Ok(())
    }

    fn register(
        &self,
        id: &str,
        session_id: String,
        command: String,
        mut process: StreamingProcess,
    ) -> BackgroundTaskSnapshot {
        let buffer = Arc::new(Mutex::new(OutputBuffer::new(
            self.settings.max_output_bytes,
        )));
        let (change_tx, _) = watch::channel(0_u64);
        let (kill_tx, kill_rx) = watch::channel(false);
        let stdout = process
            .take_stdout()
            .map(|reader| spawn_reader(reader, Arc::clone(&buffer), change_tx.clone()));
        let stderr = process
            .take_stderr()
            .map(|reader| spawn_reader(reader, Arc::clone(&buffer), change_tx.clone()));
        let entry = TaskEntry {
            session_id,
            command,
            status: BackgroundStatus::Running,
            exit_code: None,
            started_at_ms: SystemClock.now_ms(),
            finished_at_ms: None,
            buffer,
            change_tx: change_tx.clone(),
            kill_tx,
            kill_requested: false,
        };
        let snapshot = entry.snapshot(id);
        self.lock_tasks().insert(id.to_owned(), entry);
        spawn_monitor(MonitorParts {
            tasks: Arc::clone(&self.tasks),
            id: id.to_owned(),
            process,
            stdout,
            stderr,
            change_tx,
            kill_rx,
        });
        snapshot
    }
}

impl BackgroundTaskManager for InMemoryBackgroundTaskManager {
    fn start(
        &self,
        environment: Arc<dyn ExecutionEnvironment>,
        request: BackgroundStartRequest,
    ) -> BackgroundFuture<'_, Result<BackgroundTaskSnapshot, BackgroundError>> {
        Box::pin(async move {
            if request.program.trim().is_empty() {
                return Err(BackgroundError::EmptyProgram);
            }
            // 后台进程必须经执行环境准备与启动：沙箱环境在此重写 argv，
            // 配置为沙箱但不可用时由调用链路 fail closed，禁止绕过隔离直连宿主。
            let _guard = self.start_guard.lock().await;
            self.ensure_slot()?;
            let command = display_command(&request.program, &request.args);
            let process = launch_process(environment, &request).await?;
            let id = uuid::Uuid::new_v4().to_string();
            Ok(self.register(&id, request.session_id, command, process))
        })
    }

    fn list(&self, session_id: &str) -> Vec<BackgroundTaskSnapshot> {
        let tasks = self.lock_tasks();
        let mut snapshots: Vec<BackgroundTaskSnapshot> = tasks
            .iter()
            .filter(|(_, entry)| entry.session_id == session_id)
            .map(|(id, entry)| entry.snapshot(id))
            .collect();
        snapshots.sort_by(|left, right| {
            left.started_at_ms
                .cmp(&right.started_at_ms)
                .then_with(|| left.id.cmp(&right.id))
        });
        snapshots
    }

    fn output(&self, id: &str, offset: u64) -> Option<BackgroundOutput> {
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

    fn wait_output(
        &self,
        id: &str,
        offset: u64,
        wait_ms: u64,
    ) -> BackgroundFuture<'_, Option<BackgroundOutput>> {
        let id = id.to_owned();
        Box::pin(async move {
            let mut change_rx = {
                let tasks = self.lock_tasks();
                tasks.get(&id)?.change_tx.subscribe()
            };
            let deadline = Instant::now() + Duration::from_millis(wait_ms);
            loop {
                let output = self.output(&id, offset)?;
                if wait_ms == 0
                    || output.next_offset != offset
                    || output.snapshot.status.is_terminal()
                {
                    return Some(output);
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Some(output);
                }
                // watch 版本在检查之后变化时 changed() 立即返回；超时则回读最新快照。
                if tokio::time::timeout(remaining, change_rx.changed())
                    .await
                    .is_err()
                {
                    return self.output(&id, offset);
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
}

struct MonitorParts {
    tasks: Arc<Mutex<BTreeMap<String, TaskEntry>>>,
    id: String,
    process: StreamingProcess,
    stdout: Option<JoinHandle<()>>,
    stderr: Option<JoinHandle<()>>,
    change_tx: watch::Sender<u64>,
    kill_rx: watch::Receiver<bool>,
}

struct ExitOutcome {
    status: BackgroundStatus,
    exit_code: Option<i32>,
}

fn spawn_reader<R>(
    mut reader: R,
    buffer: Arc<Mutex<OutputBuffer>>,
    change_tx: watch::Sender<u64>,
) -> JoinHandle<()>
where
    R: AsyncReadExt + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut chunk = [0_u8; READ_CHUNK_BYTES];
        loop {
            match reader.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    if let Ok(mut buffer) = buffer.lock() {
                        buffer.push(&chunk[..read]);
                    }
                    change_tx.send_modify(|version| *version = version.wrapping_add(1));
                }
            }
        }
    })
}

fn spawn_monitor(parts: MonitorParts) {
    tokio::spawn(async move {
        let MonitorParts {
            tasks,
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
        {
            let mut guard = tasks.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(entry) = guard.get_mut(&id) {
                entry.status = outcome.status;
                entry.exit_code = outcome.exit_code;
                entry.finished_at_ms = Some(SystemClock.now_ms());
            }
        }
        // 终态也推进版本，唤醒所有等待新输出或终态的 background_output。
        change_tx.send_modify(|version| *version = version.wrapping_add(1));
    });
}

async fn wait_for_exit(
    process: &mut StreamingProcess,
    kill_rx: &mut watch::Receiver<bool>,
) -> ExitOutcome {
    loop {
        if *kill_rx.borrow() {
            let _ = process.terminate();
            let exit_code = process.wait().await.unwrap_or(None);
            return ExitOutcome {
                status: BackgroundStatus::Killed,
                exit_code,
            };
        }
        match process.try_wait() {
            Ok(Some(code)) => {
                let status = if code == 0 {
                    BackgroundStatus::Succeeded
                } else {
                    BackgroundStatus::Failed
                };
                return ExitOutcome {
                    status,
                    exit_code: Some(code),
                };
            }
            Ok(None) => {
                // 退出检测与终止信号共用轮询窗口：收到 kill 立即唤醒，否则 25ms 后再查退出。
                match tokio::time::timeout(POLL_INTERVAL, kill_rx.changed()).await {
                    Ok(Ok(())) => {}
                    Ok(Err(_)) => tokio::time::sleep(POLL_INTERVAL).await,
                    Err(_) => {}
                }
            }
            Err(_) => {
                return ExitOutcome {
                    status: BackgroundStatus::Failed,
                    exit_code: None,
                };
            }
        }
    }
}

async fn drain_reader(handle: &mut Option<JoinHandle<()>>, deadline: Instant) {
    let Some(join) = handle.as_mut() else {
        return;
    };
    if tokio::time::timeout_at(deadline, &mut *join).await.is_err() {
        join.abort();
    }
    *handle = None;
}

fn display_command(program: &str, args: &[String]) -> String {
    if args.is_empty() {
        program.to_owned()
    } else {
        format!("{program} {}", args.join(" "))
    }
}

fn map_environment_error(error: ExecutionEnvironmentError) -> BackgroundError {
    BackgroundError::Spawn(error.to_string())
}

async fn launch_process(
    environment: Arc<dyn ExecutionEnvironment>,
    request: &BackgroundStartRequest,
) -> Result<StreamingProcess, BackgroundError> {
    let execution_request = ExecutionRequest {
        program: request.program.clone(),
        args: request.args.clone(),
        cwd: request.cwd.clone(),
        timeout_ms: None,
        mode: ExecutionMode::Pipe,
        max_output_bytes: STREAMING_CAPTURE_BYTES,
    };
    let prepared = environment
        .prepare(execution_request)
        .map_err(map_environment_error)?;
    environment
        .spawn_streaming(prepared)
        .await
        .map_err(map_environment_error)
}
