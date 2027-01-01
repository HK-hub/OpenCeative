//! 终端与本地附件副作用执行：`terminal.*` RPC 与 `attach` 文件读取。

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use oc_client::CoreClient;
use oc_protocol::{MessageAttachment, MessageAttachmentKind, TerminalSpawnParams};
use tokio::sync::mpsc;

use super::effect_extra::EffectExt;
use super::event::AppEvent;
use super::runtime_ops::fail;
use crate::i18n::Text;

/// 单附件大小上限（8 MiB，避免把过大文件经 IPC 传入）。
const MAX_ATTACHMENT_BYTES: u64 = 8 * 1024 * 1024;

/// 尝试执行终端/附件类副作用；未命中返回原副作用。
pub(super) async fn try_execute(
    client: CoreClient,
    ext: EffectExt,
    tx: mpsc::UnboundedSender<AppEvent>,
) -> Result<(), EffectExt> {
    match ext {
        EffectExt::TerminalList { session_id } => {
            let filter = if session_id.is_empty() {
                None
            } else {
                Some(session_id.as_str())
            };
            match client.list_terminals(filter).await {
                Ok(sessions) => {
                    let _ = tx.send(AppEvent::TerminalsLoaded(sessions));
                }
                Err(error) => fail(&tx, Text::CtxTerminalList, error),
            }
        }
        EffectExt::TerminalSpawn {
            session_id,
            command,
            cols,
            rows,
        } => {
            let (program, args) = split_command(command);
            let params = TerminalSpawnParams {
                session_id: if session_id.is_empty() {
                    None
                } else {
                    Some(session_id)
                },
                name: None,
                program,
                args,
                cwd: None,
                cols: Some(cols),
                rows: Some(rows),
            };
            match client.spawn_terminal(params).await {
                Ok(session) => {
                    let _ = tx.send(AppEvent::TerminalSpawned(session));
                }
                Err(error) => fail(&tx, Text::CtxTerminalSpawn, error),
            }
        }
        EffectExt::TerminalWrite {
            terminal_id,
            data_base64,
        } => {
            if let Err(error) = client.write_terminal(&terminal_id, &data_base64).await {
                fail(&tx, Text::CtxTerminalWrite, error);
            }
        }
        EffectExt::TerminalRead {
            terminal_id,
            after_cursor,
        } => match client
            .read_terminal(&terminal_id, Some(after_cursor), None)
            .await
        {
            Ok(result) => {
                let _ = tx.send(AppEvent::TerminalOutput {
                    terminal_id,
                    data_base64: result.data_base64,
                    next_cursor: result.next_cursor,
                    status: result.status,
                    exit_code: result.exit_code,
                });
            }
            Err(error) => fail(&tx, Text::CtxTerminalRead, error),
        },
        EffectExt::TerminalKill { terminal_id } => match client.kill_terminal(&terminal_id).await {
            Ok(_) => {
                let _ = tx.send(AppEvent::TerminalClosed(terminal_id));
            }
            Err(error) => fail(&tx, Text::CtxTerminalKill, error),
        },
        EffectExt::TerminalRemove { terminal_id } => {
            match client.remove_terminal(&terminal_id).await {
                Ok(_) => {
                    let _ = tx.send(AppEvent::TerminalClosed(terminal_id));
                }
                Err(error) => fail(&tx, Text::CtxTerminalRemove, error),
            }
        }
        EffectExt::TerminalResize {
            terminal_id,
            cols,
            rows,
        } => match client.resize_terminal(&terminal_id, cols, rows).await {
            Ok(session) => {
                let _ = tx.send(AppEvent::TerminalResized(session));
            }
            Err(error) => fail(&tx, Text::CtxTerminalResize, error),
        },
        EffectExt::AttachFile { path } => attach_file(path, &tx).await,
        other => return Err(other),
    }
    Ok(())
}

fn split_command(command: Option<String>) -> (Option<String>, Vec<String>) {
    let Some(command) = command else {
        return (None, Vec::new());
    };
    let mut parts = command.split_whitespace();
    let program = parts.next().map(str::to_owned);
    let args = parts.map(str::to_owned).collect();
    (program, args)
}

async fn attach_file(path: String, tx: &mpsc::UnboundedSender<AppEvent>) {
    let size = tokio::task::spawn_blocking({
        let path = path.clone();
        move || std::fs::metadata(&path).map(|meta| meta.len())
    })
    .await;
    let size = match size {
        Ok(Ok(size)) => size,
        Ok(Err(error)) => {
            fail(tx, Text::CtxAttachFile, error);
            return;
        }
        Err(error) => {
            fail(tx, Text::CtxAttachFile, error);
            return;
        }
    };
    if size > MAX_ATTACHMENT_BYTES {
        fail(
            tx,
            Text::CtxAttachFile,
            format!("附件超过 {MAX_ATTACHMENT_BYTES} 字节上限"),
        );
        return;
    }
    let bytes = tokio::task::spawn_blocking({
        let path = path.clone();
        move || std::fs::read(&path)
    })
    .await;
    let bytes = match bytes {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(error)) => {
            fail(tx, Text::CtxAttachFile, error);
            return;
        }
        Err(error) => {
            fail(tx, Text::CtxAttachFile, error);
            return;
        }
    };
    let name = Path::new(&path)
        .file_name()
        .map(|value| value.to_string_lossy().into_owned());
    let mime_type = mime_from_path(&path);
    let kind = if mime_type.starts_with("image/") {
        MessageAttachmentKind::Image
    } else {
        MessageAttachmentKind::File
    };
    let attachment = MessageAttachment {
        kind,
        name,
        mime_type,
        data_base64: Some(STANDARD.encode(bytes)),
        url: None,
    };
    let _ = tx.send(AppEvent::AttachmentLoaded(attachment));
}

/// 按扩展名推断 MIME 类型。
pub(crate) fn mime_from_path(path: &str) -> String {
    let ext = Path::new(path)
        .extension()
        .map(|value| value.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "json" => "application/json",
        "md" | "txt" => "text/plain",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    };
    mime.to_owned()
}
