//! 本地输入草稿暂存与推理强度选择命令（`/stash`、`/effort`）。

use serde_json::json;

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::modal::{DeleteConfirm, Overlay, PromptState};
use super::state::AppState;
use crate::i18n::Text;

/// 推理强度合法取值（与 Codex/OpenAI 兼容推理档位一致）。
pub const REASONING_EFFORTS: [&str; 5] = ["minimal", "low", "medium", "high", "xhigh"];
/// `/stash pop` 恢复最近暂存草稿。
const STASH_POP: &str = "pop";
/// `/effort clear` 清除推理强度覆盖。
const EFFORT_CLEAR: &str = "clear";

/// 处理 `/stash` 与 `/effort`；未识别返回 `None`。
pub fn execute(state: &mut AppState, name: &str, args: &str) -> Option<Vec<Effect>> {
    match name {
        "effort" => Some(effort_command(state, args.trim())),
        "stash" if args.trim() == STASH_POP => Some(pop_stash(state)),
        "delete" | "archive" => Some(confirm_lifecycle(state, name, args.trim())),
        "editor" => Some(super::editor::open_editor(state)),
        "pwd" => Some(pwd_command(state)),
        _ => None,
    }
}

/// `/pwd`：显示当前会话工作目录。
fn pwd_command(state: &mut AppState) -> Vec<Effect> {
    let Some(cwd) = state
        .active
        .as_ref()
        .map(|active| active.session.cwd.clone())
    else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    state.set_notice(crate::i18n::LocalizedText::with_args(
        Text::StatusPart,
        vec![
            crate::i18n::Arg::key(Text::LabelWorkspace),
            crate::i18n::Arg::literal(cwd),
        ],
    ));
    Vec::new()
}

/// `/delete [session_id]` 与 `/archive [session_id]`：确认或提交归档/取消归档。
fn confirm_lifecycle(state: &mut AppState, name: &str, args: &str) -> Vec<Effect> {
    let Some(lease_epoch) = super::keys_panels::lease_or_notice(state) else {
        return Vec::new();
    };
    let target = if args.is_empty() {
        state.active.as_ref().map(|active| active.session.clone())
    } else {
        state
            .sessions
            .iter()
            .find(|session| session.id == args)
            .cloned()
    };
    let Some(session) = target else {
        state.set_notice(Text::NoticeSessionNotOpen);
        return Vec::new();
    };
    if name == "delete" {
        state.overlay = Some(Overlay::DeleteConfirm(DeleteConfirm {
            session_id: session.id,
            title: session.title,
        }));
        return Vec::new();
    }
    let archived = !state.archived_sessions.contains(&session.id);
    vec![Effect::ArchiveSession {
        session_id: session.id,
        lease_epoch,
        archived,
    }]
}

/// `/effort [minimal|low|medium|high|xhigh|clear]`：选择或清除推理强度。
fn effort_command(state: &mut AppState, args: &str) -> Vec<Effect> {
    let Some(session_id) = state
        .active
        .as_ref()
        .map(|active| active.session.id.clone())
    else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    if args.eq_ignore_ascii_case(EFFORT_CLEAR)
        || state.settings.reasoning_effort.is_none() && args.is_empty()
    {
        state.settings.reasoning_effort = None;
        state.set_notice(Text::NoticeReasoningEffortCleared);
        return vec![
            Effect::Extra(EffectExt::SaveSettings(Box::new(state.settings.clone()))),
            Effect::UnsetSessionConfig {
                session_id,
                key: state.settings.reasoning_effort_key.clone(),
            },
        ];
    }
    if args.is_empty() {
        state.overlay = Some(Overlay::Prompt(PromptState::new(
            super::modal::PromptPurpose::EditConfigValue {
                key: state.settings.reasoning_effort_key.clone(),
            },
            Text::PromptReasoningEffort,
            state.settings.reasoning_effort.clone().unwrap_or_default(),
        )));
        return Vec::new();
    }
    let Some(effort) = REASONING_EFFORTS
        .iter()
        .find(|candidate| candidate.eq_ignore_ascii_case(args))
    else {
        state.set_notice(Text::NoticeInvalidValue);
        return Vec::new();
    };
    state.settings.reasoning_effort = Some((*effort).to_owned());
    state.set_notice(Text::NoticeReasoningEffort);
    vec![
        Effect::Extra(EffectExt::SaveSettings(Box::new(state.settings.clone()))),
        Effect::SetSessionConfig {
            session_id,
            key: state.settings.reasoning_effort_key.clone(),
            value: json!(effort),
        },
    ]
}

/// 恢复最近一个暂存草稿（按名称排序取最大键，保证确定性）。
fn pop_stash(state: &mut AppState) -> Vec<Effect> {
    let Some(name) = state.settings.stashes.keys().next_back().cloned() else {
        state.set_notice(Text::NoticeStashEmpty);
        return Vec::new();
    };
    if let Some(draft) = state.settings.stashes.remove(&name) {
        state.composer.set_text(draft);
        state.set_notice(Text::NoticeStashRestored);
        return vec![Effect::Extra(EffectExt::SaveSettings(Box::new(
            state.settings.clone(),
        )))];
    }
    state.set_notice(Text::NoticeStashEmpty);
    Vec::new()
}
