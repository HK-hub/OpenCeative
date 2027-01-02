//! T5 slash 命令：运行诊断、用量账单、上下文统计、计划模式与内置 Agent 指令。
//!
//! `/init` 与 `/review` 不直接写文件或调用外部进程，而是把内置指令作为普通
//! 用户消息提交给 Agent Loop（忙碌时进入 Inbox），确保走统一权限、审批与审计。

use oc_protocol::config_keys;
use serde_json::json;

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::keys_panels::active_session_id;
use super::modal::{Overlay, PanelKind, SettingsTab};
use super::permission_mode::PermissionMode;
use super::state::AppState;
use crate::i18n::{Locale, LocalizedText, Text, text};

/// `/plan off` 与 `/plan default` 用于退出计划模式。
const PLAN_EXIT_ARGS: [&str; 2] = ["off", "default"];
/// `/init` 指令（中文）。
const INIT_PROMPT_ZH: &str = "请分析当前仓库，并在根目录创建或更新 AGENTS.md：概述项目结构、构建与测试命令、代码风格与协作约定，保持简洁可执行。完成后说明你写入或修改了什么。";
/// `/init` 指令（英文）。
const INIT_PROMPT_EN: &str = "Analyze this repository and create or update AGENTS.md at its root: outline the project structure, build and test commands, and coding conventions, keeping it concise and actionable. Then summarize what you wrote or changed.";
/// `/review` 指令（中文）。
const REVIEW_PROMPT_ZH: &str = "请审查当前工作区未提交的改动（参考 git diff），按严重程度列出问题、风险与改进建议，并说明需要修改的文件。";
/// `/review` 指令（英文）。
const REVIEW_PROMPT_EN: &str = "Review the uncommitted changes in this workspace (see git diff). List issues, risks, and suggested fixes ordered by severity, and name the files to change.";

/// 尝试执行 T5 命令；未识别返回 `None`。
pub fn execute(state: &mut AppState, name: &str, args: &str) -> Option<Vec<Effect>> {
    let args = args.trim();
    let effects = match name {
        "doctor" => vec![Effect::Extra(EffectExt::LoadHealth)],
        "usage" | "cost" => usage_command(state),
        "context" => context_command(state),
        "hooks" => hooks_command(state),
        "timeline" => open_timeline(state),
        "plan" => plan_command(state, args),
        "tab" => tab_command(state, args),
        "keymap" => open_keymap(state),
        "raw" => open_raw_transcript(state),
        "ps" => super::keys_extra::open_panel(state, PanelKind::Background),
        "stop" => stop_command(state),
        "init" => agent_prompt_command(state, init_prompt(state.locale).to_owned()),
        "review" => agent_prompt_command(state, review_prompt(state.locale, args)),
        _ => return None,
    };
    Some(effects)
}

/// `/tab [next|prev|close|list]`：切换、关闭或列出会话标签。
fn tab_command(state: &mut AppState, args: &str) -> Vec<Effect> {
    match args.trim() {
        "" | "list" => show_tabs(state),
        "next" => super::tabs::next(state),
        "prev" | "previous" => super::tabs::previous(state),
        "close" => super::tabs::close_current(state),
        _ => {
            state.set_notice(Text::NoticeInvalidValue);
            Vec::new()
        }
    }
}

fn show_tabs(state: &mut AppState) -> Vec<Effect> {
    let active_id = active_session_id(state);
    let active_label = text(state.locale, Text::SessionTagActive);
    let lines = state
        .tabs
        .iter()
        .enumerate()
        .map(|(index, id)| {
            let title = state
                .sessions
                .iter()
                .find(|session| &session.id == id)
                .map(|session| session.title.clone())
                .unwrap_or_else(|| id.clone());
            let marker = if active_id.as_deref() == Some(id.as_str()) {
                format!(" [{active_label}]")
            } else {
                String::new()
            };
            format!("{}. {title}{marker}", index + 1)
        })
        .collect();
    state.overlay = Some(Overlay::TextOutput {
        title: Text::Sessions,
        lines,
        scroll: 0,
    });
    Vec::new()
}

fn open_keymap(state: &mut AppState) -> Vec<Effect> {
    state.overlay = Some(Overlay::Settings {
        tab: SettingsTab::Keymap,
        selected: 0,
    });
    Vec::new()
}

fn open_raw_transcript(state: &mut AppState) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    if active.projection.transcript.is_empty() {
        state.set_notice(Text::ReaderEmpty);
        return Vec::new();
    }
    state.overlay = Some(Overlay::RawTranscript { scroll: 0 });
    Vec::new()
}

/// `/stop`：只收集属于当前会话的 running 后台任务与终端，并要求确认。
fn stop_command(state: &mut AppState) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    vec![Effect::PrepareStopSessionTasks {
        session_id: active.session.id.clone(),
    }]
}

/// `/usage` 与 `/cost`：有活动会话时按会话过滤，否则查询全局汇总。
fn usage_command(state: &mut AppState) -> Vec<Effect> {
    let session_id = state
        .active
        .as_ref()
        .map(|active| active.session.id.clone());
    vec![Effect::Extra(EffectExt::LoadUsage { session_id })]
}

/// `/context`：需要活动会话读取摘要与配置窗口。
fn context_command(state: &mut AppState) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    vec![Effect::Extra(EffectExt::LoadContext {
        session_id: active.session.id.clone(),
    })]
}

/// `/hooks`：读取 `hooks.*` 配置定义与当前生效值（只读）。
fn hooks_command(state: &mut AppState) -> Vec<Effect> {
    let session_id = state
        .active
        .as_ref()
        .map(|active| active.session.id.clone());
    vec![Effect::Extra(EffectExt::LoadHooks { session_id })]
}

/// `/timeline`：打开转录条目时间线（Enter 跳转到对应条目）。
fn open_timeline(state: &mut AppState) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    if active.projection.transcript.is_empty() {
        state.set_notice(Text::ReaderEmpty);
        return Vec::new();
    }
    state.overlay = Some(Overlay::Timeline { selected: 0 });
    Vec::new()
}

/// `/plan [off|default]`：切换到计划权限模式或恢复默认模式。
fn plan_command(state: &mut AppState, args: &str) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    let exit = PLAN_EXIT_ARGS
        .iter()
        .any(|value| value.eq_ignore_ascii_case(args));
    let target = if exit {
        PermissionMode::Default
    } else {
        PermissionMode::Plan
    };
    let session_id = active.session.id.clone();
    if let Some(active) = state.active.as_mut() {
        active.permission_mode = target.as_str().to_owned();
    }
    state.set_notice(LocalizedText::with_literal(
        Text::NoticePermissionMode,
        target.as_str(),
    ));
    vec![Effect::SetSessionConfig {
        session_id,
        key: config_keys::PERMISSION_MODE.to_owned(),
        value: json!(target.as_str()),
    }]
}

/// 把内置指令作为用户消息提交（忙碌时入队），复用标准 turn 链路。
fn agent_prompt_command(state: &mut AppState, prompt: String) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    let Some(lease_epoch) = active.lease_epoch() else {
        state.set_notice(Text::NoticeReadOnlySend);
        return Vec::new();
    };
    let session_id = active.session.id.clone();
    if active.is_busy() {
        state.set_notice(Text::NoticeMessageQueued);
        vec![Effect::EnqueueInbox {
            session_id,
            lease_epoch,
            prompt,
            attachments: Vec::new(),
        }]
    } else {
        vec![Effect::SubmitTurn {
            session_id,
            lease_epoch,
            prompt,
            attachments: Vec::new(),
        }]
    }
}

/// `/init` 指令文本。
fn init_prompt(locale: Locale) -> &'static str {
    match locale {
        Locale::ZhCn => INIT_PROMPT_ZH,
        Locale::EnUs => INIT_PROMPT_EN,
    }
}

/// `/review` 指令文本；`extra` 非空时附在末尾作为补充要求。
fn review_prompt(locale: Locale, extra: &str) -> String {
    let base = match locale {
        Locale::ZhCn => REVIEW_PROMPT_ZH,
        Locale::EnUs => REVIEW_PROMPT_EN,
    };
    if extra.is_empty() {
        return base.to_owned();
    }
    match locale {
        Locale::ZhCn => format!("{base}\n\n补充要求：{extra}"),
        Locale::EnUs => format!("{base}\n\nAdditional instructions: {extra}"),
    }
}
