//! 输入提交与 slash 命令执行。
//!
//! 该模块只做「命令 → 状态变更 + 副作用」的映射，所有用户可见文案
//! 通过 [`Text`] 键延迟渲染，避免切换语言后残留旧文案。

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use oc_protocol::config_keys;
use serde_json::json;

use super::event::Effect;
use super::keys_question::build_question_effects;
use super::permission_mode::PermissionMode;
use super::state::{ActiveSession, AppState, Overlay};
use crate::i18n::{Arg, LocalizedText, Text, text};
use crate::theme::ThemeMode;

/// 新会话默认工作模式（必须与 Core 模式目录中的 ID 一致）。
pub const DEFAULT_SESSION_MODE: &str = "code";
/// 客户端 Shell 标识前缀。
const SHELL_ID_PREFIX: &str = "sh";
/// 进程内 Shell 序号，避免同一纳秒重复。
static SHELL_SEQUENCE: AtomicU64 = AtomicU64::new(1);

/// 提交输入框内容：`/` 进入命令执行，其余按空闲提交 / 忙碌入队处理。
pub fn submit_composer(state: &mut AppState) -> Vec<Effect> {
    let mut effects = submit_composer_inner(state);
    if state.composer.text.is_empty() && super::drafts::clear_current_draft(state) {
        sync_save_settings(state, &mut effects);
    }
    effects
}

fn submit_composer_inner(state: &mut AppState) -> Vec<Effect> {
    let attachments = state.composer.attachments.clone();
    let text = state.composer.take();
    if text.is_empty() {
        return Vec::new();
    }
    if let Some(item_id) = state.inbox_edit.take() {
        let Some(active) = state.active.as_ref() else {
            state.set_notice(Text::NoticeNoActiveSession);
            return Vec::new();
        };
        let Some(lease_epoch) = active.lease_epoch() else {
            state.set_notice(Text::NoticeReadOnlyUpdate);
            return Vec::new();
        };
        let session_id = active.session.id.clone();
        let attachments = (!attachments.is_empty()).then_some(attachments);
        return vec![Effect::Extra(super::effect_extra::EffectExt::InboxEdit {
            session_id,
            lease_epoch,
            item_id,
            content: text,
            attachments,
        })];
    }
    if text.starts_with('/') || text.starts_with('!') {
        state.composer.attachments = attachments.clone();
    }
    if let Some(command) = text.strip_prefix('!') {
        return submit_shell_command(state, command);
    }
    if let Some(rest) = text.strip_prefix('/')
        && !rest.contains('\n')
    {
        let mut parts = rest.split_whitespace();
        let name = parts.next().unwrap_or_default();
        let args = parts.collect::<Vec<_>>().join(" ");
        return execute_command(state, name, &args);
    }
    let Some(active) = state.active.as_ref() else {
        state.composer.set_text(text);
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    let Some(lease_epoch) = active.lease_epoch() else {
        state.composer.set_text(text);
        state.set_notice(Text::NoticeReadOnlySend);
        return Vec::new();
    };
    let session_id = active.session.id.clone();
    if active.is_busy() {
        state.set_notice(Text::NoticeMessageQueued);
        vec![Effect::EnqueueInbox {
            session_id,
            lease_epoch,
            prompt: text,
            attachments,
        }]
    } else {
        vec![Effect::SubmitTurn {
            session_id,
            lease_epoch,
            prompt: text,
            attachments,
        }]
    }
}

/// 提交用户 Shell 命令；空命令打开单行输入，运行中拒绝并发。
pub(crate) fn submit_shell_command(state: &mut AppState, command: &str) -> Vec<Effect> {
    let command = command.trim();
    if command.is_empty() {
        state.overlay = Some(Overlay::Prompt(super::modal::PromptState::new(
            super::modal::PromptPurpose::ShellCommand,
            Text::PromptShellCommand,
            String::new(),
        )));
        return Vec::new();
    }
    if state.active_shell.is_some() {
        state.composer.set_text(format!("!{command}"));
        state.set_notice(Text::NoticeShellAlreadyRunning);
        return Vec::new();
    }
    let Some(active) = state.active.as_ref() else {
        state.composer.set_text(format!("!{command}"));
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    let Some(lease_epoch) = active.lease_epoch() else {
        state.composer.set_text(format!("!{command}"));
        state.set_notice(Text::NoticeReadOnlySend);
        return Vec::new();
    };
    let session_id = active.session.id.clone();
    let shell_id = next_shell_id();
    state.active_shell = Some(super::shell::PendingShell {
        shell_id: shell_id.clone(),
        command: command.to_owned(),
    });
    state.set_notice(Text::NoticeShellStarted);
    vec![Effect::Extra(
        super::effect_extra::EffectExt::ShellExecute {
            session_id,
            lease_epoch,
            shell_id,
            command: command.to_owned(),
        },
    )]
}

fn next_shell_id() -> String {
    let sequence = SHELL_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    format!("{SHELL_ID_PREFIX}-{nanos:x}-{sequence:x}")
}

/// 执行一个 slash 命令。
pub fn execute_command(state: &mut AppState, name: &str, args: &str) -> Vec<Effect> {
    let name = super::commands::canonical(name);
    let mut effects = execute_command_inner(state, name, args);
    if super::commands::find(name).is_some() && state.settings.record_command(name) {
        sync_save_settings(state, &mut effects);
    }
    effects
}

/// 将已存在的 SaveSettings 刷新为最新快照；不存在则追加一个。
fn sync_save_settings(state: &AppState, effects: &mut Vec<Effect>) {
    let mut refreshed = false;
    for effect in effects.iter_mut() {
        if let Effect::Extra(super::effect_extra::EffectExt::SaveSettings(settings)) = effect {
            **settings = state.settings.clone();
            refreshed = true;
        }
    }
    if !refreshed {
        effects.push(Effect::Extra(super::effect_extra::EffectExt::SaveSettings(
            Box::new(state.settings.clone()),
        )));
    }
}

fn execute_command_inner(state: &mut AppState, name: &str, args: &str) -> Vec<Effect> {
    match name {
        "help" => {
            state.overlay = Some(Overlay::Help);
            Vec::new()
        }
        "new" => create_session(state),
        "sessions" => {
            if state.sessions.is_empty() {
                state.set_notice(Text::NoSessions);
            } else {
                state.overlay = Some(Overlay::SessionPicker {
                    query: String::new(),
                    selected: 0,
                });
            }
            Vec::new()
        }
        "model" => open_picker(state, PickerKind::Model),
        "mode" => open_picker(state, PickerKind::Mode),
        "agent" => open_picker(state, PickerKind::Agent),
        "permissions" => cycle_permission_mode(state),
        "compact" => compact_session(state),
        "status" => {
            show_status(state);
            Vec::new()
        }
        "theme" => {
            let args = args.trim();
            if args.is_empty() {
                return super::keys_extra::open_theme_picker(state);
            }
            match ThemeMode::parse(args) {
                Some(theme) => {
                    state.apply_theme(theme);
                    state.set_notice(LocalizedText::with_literal(
                        Text::NoticeThemeApplied,
                        theme.name(),
                    ));
                    vec![Effect::Extra(super::effect_extra::EffectExt::SaveSettings(
                        Box::new(state.settings.clone()),
                    ))]
                }
                None => {
                    state.set_notice(Text::NoticeInvalidValue);
                    Vec::new()
                }
            }
        }
        "lang" => {
            state.locale = state.locale.toggle();
            state.set_notice(LocalizedText::with_literal(
                Text::NoticeLangToggled,
                state.locale.as_str(),
            ));
            Vec::new()
        }
        "clear" => {
            if state.inline_mode {
                state.inline_committed_items = state
                    .active
                    .as_ref()
                    .map_or(0, |active| active.projection.transcript.len());
                state.clear_transcript = false;
            } else {
                state.clear_transcript = true;
            }
            state.transcript_scroll = 0;
            Vec::new()
        }
        "quit" => {
            state.should_quit = true;
            vec![Effect::Shutdown]
        }
        other => match super::commands_extra::execute(state, other, args) {
            Some(effects) => effects,
            None => {
                state.set_notice(LocalizedText::with_literal(
                    Text::NoticeUnknownCommand,
                    other,
                ));
                Vec::new()
            }
        },
    }
}

/// 选择器类别。
#[derive(Debug, Clone, Copy)]
enum PickerKind {
    /// 模型。
    Model,
    /// 工作模式。
    Mode,
    /// Agent Profile。
    Agent,
}

/// 目录非空时打开对应选择器，否则提示未加载。
fn open_picker(state: &mut AppState, kind: PickerKind) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        state.set_notice(picker_empty_notice(kind));
        return Vec::new();
    };
    let entries: usize = match kind {
        PickerKind::Model => active.models.len(),
        PickerKind::Mode => active.modes.len(),
        PickerKind::Agent => active.agents.len(),
    };
    if entries == 0 {
        state.set_notice(picker_empty_notice(kind));
        return Vec::new();
    }
    state.overlay = Some(match kind {
        PickerKind::Model => Overlay::ModelPicker { selected: 0 },
        PickerKind::Mode => Overlay::ModePicker { selected: 0 },
        PickerKind::Agent => Overlay::AgentPicker { selected: 0 },
    });
    Vec::new()
}

/// 选择器为空时的提示文案键。
const fn picker_empty_notice(kind: PickerKind) -> Text {
    match kind {
        PickerKind::Model => Text::NoticeEmptyModels,
        PickerKind::Mode => Text::NoticeEmptyModes,
        PickerKind::Agent => Text::NoticeEmptyAgents,
    }
}

/// 新建会话：沿用当前会话模式，否则使用默认模式。
fn create_session(state: &mut AppState) -> Vec<Effect> {
    let Some(project_id) = state
        .active
        .as_ref()
        .map(|active| active.session.project_id.clone())
        .or_else(|| state.projects.first().map(|project| project.id.clone()))
    else {
        state.set_notice(Text::NoticeNoProjects);
        return Vec::new();
    };
    let mode = state
        .active
        .as_ref()
        .map(|active| active.session.mode.clone())
        .unwrap_or_else(|| DEFAULT_SESSION_MODE.to_owned());
    state.set_notice(Text::NoticeCreatingSession);
    vec![Effect::CreateSession {
        project_id,
        title: LocalizedText::new(Text::NewSessionTitle).render(state.locale),
        mode,
        additional_dirs: state.desired_additional_dirs(),
    }]
}

/// 循环切换权限模式并写入会话配置。
fn cycle_permission_mode(state: &mut AppState) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    let session_id = active.session.id.clone();
    let next = PermissionMode::parse(&active.permission_mode)
        .unwrap_or_default()
        .next();
    if let Some(active) = state.active.as_mut() {
        active.permission_mode = next.as_str().to_owned();
    }
    state.set_notice(LocalizedText::with_literal(
        Text::NoticePermissionMode,
        next.as_str(),
    ));
    vec![Effect::SetSessionConfig {
        session_id,
        key: config_keys::PERMISSION_MODE.to_owned(),
        value: json!(next.as_str()),
    }]
}

/// 压缩当前会话上下文。
fn compact_session(state: &mut AppState) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    let Some(lease_epoch) = active.lease_epoch() else {
        state.set_notice(Text::NoticeReadOnlyCompact);
        return Vec::new();
    };
    let session_id = active.session.id.clone();
    state.set_notice(Text::NoticeCompacting);
    vec![Effect::CompactSession {
        session_id,
        lease_epoch,
    }]
}

/// 组装 `/status` 详情提示。
fn show_status(state: &mut AppState) {
    let Some(active) = state.active.as_ref() else {
        state.set_notice(Text::NoticeSessionNotOpen);
        return;
    };
    let args = status_parts(state, active)
        .into_iter()
        .map(Arg::nested)
        .collect();
    state.set_notice(LocalizedText::with_args(Text::StatusDetailLine, args));
}

/// 状态详情分段（标签本地化，值原样展示）。
fn status_parts(state: &AppState, active: &ActiveSession) -> Vec<LocalizedText> {
    let locale = state.locale;
    let model = if active.model.is_empty() {
        text(locale, Text::DefaultLabel)
    } else {
        active.model.as_str()
    };
    let agent = active
        .session
        .agent_profile
        .as_deref()
        .unwrap_or_else(|| text(locale, Text::DefaultLabel));
    vec![
        labeled(Text::LabelSession, &active.session.id),
        labeled(Text::LabelMode, &active.session.mode),
        labeled(Text::LabelModel, model),
        labeled(Text::LabelAgent, agent),
        labeled(Text::LabelPermission, &active.permission_mode),
        controller_state(active),
        labeled(Text::LabelWorkspace, &active.session.cwd),
        billing_summary(active),
    ]
}

/// 「标签 值」分段。
fn labeled(key: Text, value: &str) -> LocalizedText {
    LocalizedText::with_args(Text::StatusPart, vec![Arg::Key(key), Arg::literal(value)])
}

/// 控制权分段。
fn controller_state(active: &ActiveSession) -> LocalizedText {
    if let Some(epoch) = active.lease_epoch() {
        return LocalizedText::with_literal(Text::ControllerEpochValue, epoch.to_string());
    }
    LocalizedText::new(if active.read_only {
        Text::ControllerReadOnly
    } else {
        Text::ControllerUnclaimed
    })
}

/// 账单分段。
fn billing_summary(active: &ActiveSession) -> LocalizedText {
    let Some(cost) = active.cost.as_ref() else {
        return LocalizedText::new(Text::NoBilling);
    };
    LocalizedText::with_args(
        Text::CostSummary,
        vec![
            Arg::literal(cost.requests.to_string()),
            Arg::literal(cost.input_tokens.to_string()),
            Arg::literal(cost.output_tokens.to_string()),
            Arg::literal(format!(
                "{:.4}",
                cost.total_cost_micros as f64 / 1_000_000.0
            )),
        ],
    )
}

/// 让问题表单构建并提交回答（供 overlay 层调用）。
pub fn submit_question(state: &mut AppState, form: &super::state::QuestionForm) -> Vec<Effect> {
    build_question_effects(state, form)
}
