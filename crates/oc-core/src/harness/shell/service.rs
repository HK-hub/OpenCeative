//! 默认用户 Shell 服务：借道统一 ToolExecutor，并以 append-only 事件落库结果。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use oc_protocol::{EventKind, tools};
use serde_json::json;
use tokio::sync::watch;

use crate::constants::event_payload;
use crate::domain::repositories::Repositories;
use crate::harness::error::HarnessError;
use crate::harness::provider::ProviderToolCall;
use crate::harness::session_scope::SessionSettingsResolver;
use crate::harness::settings::SettingsProvider;
use crate::harness::tool_executor::{
    ToolBinding, ToolEventPolicy, ToolExecutionRequest, ToolExecutor,
};
use crate::harness::tools::InMemoryToolActivation;

use super::ports::{ShellError, ShellFuture, UserShell};
use super::types::{UserShellRequest, UserShellResult, UserShellStatus};

const SHELL_RUN_PREFIX: &str = "shell-run-";
const SHELL_TURN_PREFIX: &str = "shell-turn-";
const SHELL_CALL_PREFIX: &str = "shell-call-";
const SHELL_MODE_PIPE: &str = "pipe";
const STATUS_ERROR: &str = "error";
const STATUS_CANCELLED: &str = "cancelled";
const OUTPUT_CANCELLED: &str = "Shell 命令已取消";
const OUTPUT_FAILED_PREFIX: &str = "Shell 执行失败：";

/// 用户 Shell 服务依赖。
pub struct UserShellDeps {
    /// 仓储集合。
    pub repositories: Repositories,
    /// 统一工具执行器。
    pub executor: Arc<dyn ToolExecutor>,
    /// 会话作用域设置解析器。
    pub scope_resolver: Arc<dyn SessionSettingsResolver>,
    /// 基础设置提供者。
    pub settings: Arc<dyn SettingsProvider>,
}

struct RunningShell {
    session_id: String,
    cancel: watch::Sender<bool>,
}

struct ShellRegistration {
    running: Arc<Mutex<HashMap<String, RunningShell>>>,
    shell_id: String,
}

impl Drop for ShellRegistration {
    fn drop(&mut self) {
        let mut running = self
            .running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        running.remove(&self.shell_id);
    }
}

/// 默认用户 Shell 服务。
pub struct DefaultUserShell {
    deps: UserShellDeps,
    running: Arc<Mutex<HashMap<String, RunningShell>>>,
}

impl DefaultUserShell {
    /// 使用依赖集合创建服务。
    pub fn new(deps: UserShellDeps) -> Self {
        Self {
            deps,
            running: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn register(
        &self,
        session_id: &str,
        shell_id: &str,
        max_concurrent: u32,
    ) -> Result<(watch::Receiver<bool>, ShellRegistration), ShellError> {
        let mut running = self
            .running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if running.contains_key(shell_id) {
            return Err(ShellError::InvalidRequest(format!(
                "shell_id 已存在：{shell_id}"
            )));
        }
        let active = running
            .values()
            .filter(|entry| entry.session_id == session_id)
            .count();
        if active >= max_concurrent as usize {
            return Err(ShellError::TooManyRunning {
                max: max_concurrent,
            });
        }
        let (cancel_tx, cancel_rx) = watch::channel(false);
        running.insert(
            shell_id.to_owned(),
            RunningShell {
                session_id: session_id.to_owned(),
                cancel: cancel_tx,
            },
        );
        Ok((
            cancel_rx,
            ShellRegistration {
                running: Arc::clone(&self.running),
                shell_id: shell_id.to_owned(),
            },
        ))
    }
}

impl UserShell for DefaultUserShell {
    fn execute<'a>(
        &'a self,
        request: UserShellRequest,
    ) -> ShellFuture<'a, Result<UserShellResult, ShellError>> {
        Box::pin(async move { self.execute_inner(request).await })
    }

    fn cancel(&self, session_id: &str, shell_id: &str) -> bool {
        let running = self
            .running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        running
            .get(shell_id)
            .filter(|entry| entry.session_id == session_id)
            .is_some_and(|entry| entry.cancel.send(true).is_ok())
    }
}

impl DefaultUserShell {
    async fn execute_inner(
        &self,
        request: UserShellRequest,
    ) -> Result<UserShellResult, ShellError> {
        let session = self
            .deps
            .repositories
            .sessions
            .get_session(&request.session_id)
            .await?
            .ok_or(ShellError::SessionNotFound)?;
        let resolved = self
            .deps
            .scope_resolver
            .resolve(&session, self.deps.settings.snapshot())
            .await?;
        let settings = resolved.settings;
        settings.shell.validate()?;
        if !settings.shell.enabled {
            return Err(ShellError::Disabled);
        }
        let command = request.command.trim().to_owned();
        if command.is_empty() {
            return Err(ShellError::InvalidRequest("命令不能为空".to_owned()));
        }
        if command.chars().count() > settings.shell.max_command_chars {
            return Err(ShellError::InvalidRequest(format!(
                "命令不能超过 {} 个字符",
                settings.shell.max_command_chars
            )));
        }
        let shell_id = request.shell_id.trim().to_owned();
        if shell_id.is_empty() || shell_id.chars().count() > 128 {
            return Err(ShellError::InvalidRequest(
                "shell_id 必须为 1..=128 个字符".to_owned(),
            ));
        }
        let (cancel_rx, _registration) = self.register(
            &request.session_id,
            &shell_id,
            settings.shell.max_concurrent_per_session,
        )?;
        let run_id = format!("{SHELL_RUN_PREFIX}{shell_id}");
        let turn_id = format!("{SHELL_TURN_PREFIX}{shell_id}");
        let call_id = format!("{SHELL_CALL_PREFIX}{shell_id}");
        let arguments = json!({
            "command": command,
            "mode": SHELL_MODE_PIPE,
        })
        .to_string();
        let call = ProviderToolCall {
            id: call_id,
            name: tools::RUN_COMMAND.to_owned(),
            arguments: arguments.clone(),
        };
        let allowed_tools = resolved
            .allowed_tools
            .map(|names| Arc::new(names.into_iter().collect::<std::collections::BTreeSet<_>>()));
        let execution = ToolExecutionRequest {
            session_id: session.id.clone(),
            cwd: std::path::PathBuf::from(&session.cwd),
            additional_dirs: session
                .additional_dirs
                .iter()
                .map(std::path::PathBuf::from)
                .collect(),
            run_id: run_id.clone(),
            turn_id: turn_id.clone(),
            call_index: 0,
            call: call.clone(),
            tool_binding: ToolBinding::Registry,
            policy_scope: crate::harness::policy::PolicyScope {
                project_id: Some(session.project_id.clone()),
                mode: Some(session.mode.clone()),
                agent_profile: session.agent_profile.clone(),
                session_id: Some(session.id.clone()),
            },
            effective_scope: crate::config_system::EffectiveScope {
                project_id: Some(session.project_id.clone()),
                mode: Some(session.mode.clone()),
                agent_profile: session.agent_profile.clone(),
                session_id: Some(session.id.clone()),
            },
            controller_epoch: Some(request.lease_epoch),
            allowed_tools,
            tool_activation: Arc::new(InMemoryToolActivation::new()),
            delegation_depth: session.delegation_depth,
            settings,
            current_model_policy: None,
            provider: None,
            protocol: None,
            event_policy: ToolEventPolicy::CallerManaged,
        };
        let started = Instant::now();
        let outcome = self.deps.executor.execute(execution, cancel_rx).await;
        let (result, event_status) = match outcome {
            Ok(record) => {
                let status = if record.output.is_error {
                    UserShellStatus::Failed
                } else {
                    UserShellStatus::Completed
                };
                (
                    UserShellResult {
                        shell_id: shell_id.clone(),
                        status,
                        output: record.output.content,
                    },
                    record.status,
                )
            }
            Err(HarnessError::Cancelled) => (
                UserShellResult {
                    shell_id: shell_id.clone(),
                    status: UserShellStatus::Cancelled,
                    output: OUTPUT_CANCELLED.to_owned(),
                },
                STATUS_CANCELLED.to_owned(),
            ),
            Err(error) => (
                UserShellResult {
                    shell_id: shell_id.clone(),
                    status: UserShellStatus::Failed,
                    output: format!("{OUTPUT_FAILED_PREFIX}{}", error.failure_code()),
                },
                STATUS_ERROR.to_owned(),
            ),
        };
        let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.deps
            .repositories
            .events
            .append_event(
                &session.id,
                EventKind::ToolCallCompleted,
                json!({
                    event_payload::RUN_ID: run_id,
                    event_payload::TURN_ID: turn_id,
                    event_payload::TOOL_CALL_ID: call.id,
                    event_payload::TOOL_NAME: call.name,
                    event_payload::STATUS: event_status,
                    event_payload::ARGUMENTS: arguments,
                    event_payload::OUTPUT: result.output,
                    event_payload::DURATION_MS: duration_ms,
                }),
            )
            .await?;
        Ok(result)
    }
}
