//! 进程内持久终端监督器：多会话 PTY、后台输出缓冲与生命周期管理。

mod session;
mod threads;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use crate::harness::clock::{Clock, IdGenerator};
use crate::harness::execution::{TerminalSize, terminal_command};
use crate::harness::settings::SettingsProvider;
use crate::harness::terminal::{ShellResolver, SystemShellResolver};

use super::ports::TerminalSessionSupervisor;
use super::types::{
    MAX_TERMINAL_SESSIONS, TerminalFuture, TerminalOutputChunk, TerminalSessionError,
    TerminalSessionInfo, TerminalSpawnRequest,
};

/// 进程内终端会话监督器；所有会话由当前进程持有，崩溃时随进程退出。
pub struct InProcessTerminalSessionSupervisor {
    settings: Arc<dyn SettingsProvider>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
    sessions: Mutex<HashMap<String, Arc<session::SessionEntry>>>,
}

impl InProcessTerminalSessionSupervisor {
    /// 使用设置提供者、时钟与标识生成器创建监督器。
    pub fn new(
        settings: Arc<dyn SettingsProvider>,
        clock: Arc<dyn Clock>,
        ids: Arc<dyn IdGenerator>,
    ) -> Self {
        Self {
            settings,
            clock,
            ids,
            sessions: Mutex::new(HashMap::new()),
        }
    }

    fn snapshot(&self) -> Arc<crate::harness::settings::HarnessSettings> {
        self.settings.snapshot()
    }

    fn session(
        &self,
        terminal_id: &str,
    ) -> Result<Arc<session::SessionEntry>, TerminalSessionError> {
        self.sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(terminal_id)
            .cloned()
            .ok_or_else(|| TerminalSessionError::NotFound(terminal_id.to_owned()))
    }

    fn spawn_blocking(
        &self,
        request: TerminalSpawnRequest,
    ) -> Result<TerminalSessionInfo, TerminalSessionError> {
        let mut sessions = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        if sessions.len() >= MAX_TERMINAL_SESSIONS {
            return Err(TerminalSessionError::TooManySessions(MAX_TERMINAL_SESSIONS));
        }
        let settings = self.snapshot();
        let (program, args) = resolve_program(&request, &settings)?;
        let cwd = resolve_cwd(request.cwd.as_deref())?;
        let size = TerminalSize::new(
            request.cols.unwrap_or(settings.command_pty_cols),
            request.rows.unwrap_or(settings.command_pty_rows),
        )
        .map_err(|error| TerminalSessionError::InvalidRequest(error.to_string()))?;
        let scrollback = settings.command_pty_max_capture_bytes.clamp(
            super::types::MIN_TERMINAL_SESSION_SCROLLBACK_BYTES,
            super::types::MAX_TERMINAL_SESSION_SCROLLBACK_BYTES,
        );
        let id = self.ids.new_id();
        let now = self.clock.now_ms();
        let command = terminal_command(&program, &args, &cwd);
        let entry = session::SessionEntry::spawn(session::SpawnParts {
            id: id.clone(),
            session_id: request.session_id,
            name: request.name.unwrap_or_else(|| format!("terminal-{id}")),
            program,
            args,
            cwd,
            size,
            scrollback_bytes: scrollback,
            created_at_ms: now,
            command,
            clock: Arc::clone(&self.clock),
        })?;
        let info = entry.info();
        sessions.insert(id, Arc::new(entry));
        Ok(info)
    }
}

fn resolve_program(
    request: &TerminalSpawnRequest,
    settings: &crate::harness::settings::HarnessSettings,
) -> Result<(String, Vec<String>), TerminalSessionError> {
    match &request.program {
        Some(program) if !program.trim().is_empty() => {
            Ok((program.trim().to_owned(), request.args.clone()))
        }
        _ => {
            let resolved = SystemShellResolver::default()
                .resolve(
                    settings.command_shell,
                    settings.command_shell_path.as_deref(),
                )
                .map_err(|error| TerminalSessionError::InvalidRequest(error.to_string()))?;
            Ok((
                resolved.program().to_string_lossy().into_owned(),
                request.args.clone(),
            ))
        }
    }
}

fn resolve_cwd(cwd: Option<&std::path::Path>) -> Result<std::path::PathBuf, TerminalSessionError> {
    let raw = match cwd {
        Some(path) => path.to_path_buf(),
        None => std::env::current_dir()
            .map_err(|error| TerminalSessionError::Io(format!("无法读取当前工作目录：{error}")))?,
    };
    let canonical = std::fs::canonicalize(&raw)
        .map_err(|error| TerminalSessionError::InvalidRequest(format!("工作目录无效：{error}")))?;
    if !canonical.is_dir() {
        return Err(TerminalSessionError::InvalidRequest(format!(
            "工作目录不是目录：{}",
            canonical.display()
        )));
    }
    Ok(canonical)
}

impl TerminalSessionSupervisor for InProcessTerminalSessionSupervisor {
    fn spawn(
        &self,
        request: TerminalSpawnRequest,
    ) -> TerminalFuture<'_, Result<TerminalSessionInfo, TerminalSessionError>> {
        let result = self.spawn_blocking(request);
        Box::pin(async move { result })
    }

    fn write(
        &self,
        terminal_id: &str,
        data: Vec<u8>,
    ) -> TerminalFuture<'_, Result<(), TerminalSessionError>> {
        let terminal_id = terminal_id.to_owned();
        Box::pin(async move {
            let entry = self.session(&terminal_id)?;
            entry.write(data)
        })
    }

    fn read(
        &self,
        terminal_id: &str,
        after_cursor: Option<u64>,
        max_bytes: usize,
    ) -> TerminalFuture<'_, Result<TerminalOutputChunk, TerminalSessionError>> {
        let terminal_id = terminal_id.to_owned();
        Box::pin(async move {
            let entry = self.session(&terminal_id)?;
            Ok(entry.read(after_cursor.unwrap_or(0), max_bytes))
        })
    }

    fn resize(
        &self,
        terminal_id: &str,
        cols: u16,
        rows: u16,
    ) -> TerminalFuture<'_, Result<TerminalSessionInfo, TerminalSessionError>> {
        let terminal_id = terminal_id.to_owned();
        Box::pin(async move {
            let entry = self.session(&terminal_id)?;
            let size = TerminalSize::new(cols, rows)
                .map_err(|error| TerminalSessionError::InvalidRequest(error.to_string()))?;
            entry.resize(size)?;
            Ok(entry.info())
        })
    }

    fn list(
        &self,
        session_id: Option<&str>,
    ) -> TerminalFuture<'_, Result<Vec<TerminalSessionInfo>, TerminalSessionError>> {
        let session_id = session_id.map(str::to_owned);
        Box::pin(async move {
            let mut infos: Vec<TerminalSessionInfo> = self
                .sessions
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .values()
                .map(|entry| entry.info())
                .filter(|info| {
                    session_id
                        .as_deref()
                        .is_none_or(|wanted| info.session_id.as_deref() == Some(wanted))
                })
                .collect();
            infos.sort_by(|left, right| {
                left.created_at_ms
                    .cmp(&right.created_at_ms)
                    .then_with(|| left.id.cmp(&right.id))
            });
            Ok(infos)
        })
    }

    fn terminate(
        &self,
        terminal_id: &str,
    ) -> TerminalFuture<'_, Result<bool, TerminalSessionError>> {
        let terminal_id = terminal_id.to_owned();
        Box::pin(async move {
            let entry = self.session(&terminal_id)?;
            Ok(entry.terminate())
        })
    }

    fn remove(&self, terminal_id: &str) -> TerminalFuture<'_, Result<bool, TerminalSessionError>> {
        let terminal_id = terminal_id.to_owned();
        Box::pin(async move {
            let removed = self
                .sessions
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&terminal_id);
            if let Some(entry) = removed {
                entry.terminate();
                entry.close();
                Ok(true)
            } else {
                Ok(false)
            }
        })
    }
}

impl Drop for InProcessTerminalSessionSupervisor {
    fn drop(&mut self) {
        let entries: Vec<_> = self
            .sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain()
            .map(|(_, entry)| entry)
            .collect();
        for entry in entries {
            entry.terminate();
            entry.close();
        }
    }
}
