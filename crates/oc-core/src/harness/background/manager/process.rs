//! 后台任务进程启动、退出等待、读取排空与持久化输出解码辅助。

use std::sync::{Arc, Mutex};

use tokio::io::AsyncReadExt;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::domain::error::StoreError;
use crate::harness::execution::{
    ExecutionEnvironment, ExecutionEnvironmentError, ExecutionMode, ExecutionRequest,
    StreamingProcess,
};

use super::super::buffer::{OutputBuffer, read_snapshot};
use super::super::error::BackgroundError;
use super::super::types::{
    BackgroundOutput, BackgroundStartRequest, BackgroundStatus, BackgroundTaskRecord,
};
use super::entry::ExitOutcome;
use super::{POLL_INTERVAL, READ_CHUNK_BYTES, STREAMING_CAPTURE_BYTES};

/// 将仓储错误映射为后台任务错误。
pub(super) fn map_store_error(error: StoreError) -> BackgroundError {
    BackgroundError::Store(error.to_string())
}

/// 将持久化记录中的尾部字节按绝对偏移解码为增量输出。
pub(super) fn persisted_output(record: BackgroundTaskRecord, offset: u64) -> BackgroundOutput {
    let bytes = record.output.as_deref().unwrap_or(&[]);
    let (content, next_offset, lost_prefix) =
        read_snapshot(record.snapshot.total_bytes, bytes, offset);
    BackgroundOutput {
        snapshot: record.snapshot,
        content,
        next_offset,
        lost_prefix,
    }
}

/// 启动管道读取任务：持续写入有界环形缓冲并递增变化版本。
pub(super) fn spawn_reader<R>(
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

/// 等待进程退出或收到 kill 信号，返回终态与退出码。
pub(super) async fn wait_for_exit(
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

/// 在截止时间内等待读取任务排空；超时则中止读取任务。
pub(super) async fn drain_reader(handle: &mut Option<JoinHandle<()>>, deadline: Instant) {
    let Some(join) = handle.as_mut() else {
        return;
    };
    if tokio::time::timeout_at(deadline, &mut *join).await.is_err() {
        join.abort();
    }
    *handle = None;
}

/// 生成用于展示与持久化的命令行文本。
pub(super) fn display_command(program: &str, args: &[String]) -> String {
    if args.is_empty() {
        program.to_owned()
    } else {
        format!("{program} {}", args.join(" "))
    }
}

fn map_environment_error(error: ExecutionEnvironmentError) -> BackgroundError {
    BackgroundError::Spawn(error.to_string())
}

/// 经执行环境准备并以流式管道模式启动后台进程。
///
/// 沙箱环境在此重写 argv；配置为沙箱但不可用时由调用链路 fail closed，
/// 禁止绕过隔离直连宿主。
pub(super) async fn launch_process(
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
