//! 单行输入浮层提交（按用途分派）与对应辅助。

use super::commands_extra::{goal_command, search_command};
use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::keys_panels::{active_session_id, lease_or_notice};
use super::keys_settings::{apply_key_binding, parse_config_value};
use super::modal::{Overlay, PromptPurpose, PromptState, SearchMatch};
use super::search::search_transcript;
use super::state::AppState;
use crate::i18n::Text;
use oc_protocol::config_keys;

/// 提交单行输入浮层（按用途分派）。
pub fn submit_prompt(state: &mut AppState, prompt: PromptState) -> Vec<Effect> {
    let value = prompt.value.trim().to_owned();
    state.overlay = None;
    match prompt.purpose {
        PromptPurpose::SearchTranscript => search_command(state, &value),
        PromptPurpose::GoalObjective => goal_command(state, &value),
        PromptPurpose::RenameSession => rename_session(state, value),
        PromptPurpose::ExportPath => super::commands_catalog::submit_export(state, value),
        PromptPurpose::EditConfigValue { key } => {
            if key == config_keys::PERMISSION_RULES {
                save_rules(state, &key, &value)
            } else {
                let value = parse_config_value(&value);
                vec![Effect::Extra(EffectExt::SaveUserConfig { key, value })]
            }
        }
        PromptPurpose::EditKeyBinding { action } => {
            if apply_key_binding(state, &action, &value) {
                vec![Effect::Extra(EffectExt::SaveSettings(Box::new(
                    state.settings.clone(),
                )))]
            } else {
                state.overlay = Some(Overlay::Prompt(PromptState::new(
                    PromptPurpose::EditKeyBinding { action },
                    Text::PromptKeyBinding,
                    value,
                )));
                Vec::new()
            }
        }
        PromptPurpose::TerminalCommand => {
            let command = (!value.is_empty()).then_some(value);
            vec![super::update_extra::spawn_terminal_effect(state, command)]
        }
        PromptPurpose::ChangeCwd => change_cwd(state, &value),
        PromptPurpose::StashName => stash_draft(state, &value),
    }
}

fn rename_session(state: &mut AppState, title: String) -> Vec<Effect> {
    if title.is_empty() {
        state.set_notice(Text::NoticeInvalidValue);
        return Vec::new();
    }
    let Some(session_id) = active_session_id(state) else {
        return Vec::new();
    };
    let Some(lease_epoch) = lease_or_notice(state) else {
        return Vec::new();
    };
    vec![Effect::UpdateSession {
        session_id,
        lease_epoch,
        title: Some(title),
        mode: None,
        agent_profile: None,
        clear_agent_profile: false,
        cwd: None,
    }]
}

/// 提交 `/cd` 工作目录切换。
pub(super) fn change_cwd(state: &mut AppState, raw: &str) -> Vec<Effect> {
    let Some(session_id) = active_session_id(state) else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    let Some(lease_epoch) = lease_or_notice(state) else {
        return Vec::new();
    };
    let Some(cwd) = super::keys_settings::resolve_path(raw) else {
        state.set_notice(Text::NoticeInvalidValue);
        return Vec::new();
    };
    vec![Effect::UpdateSession {
        session_id,
        lease_epoch,
        title: None,
        mode: None,
        agent_profile: None,
        clear_agent_profile: false,
        cwd: Some(cwd),
    }]
}

/// 提交 `/stash` 草稿暂存。
pub(super) fn stash_draft(state: &mut AppState, name: &str) -> Vec<Effect> {
    let name = name.trim();
    if name.is_empty() {
        state.set_notice(Text::NoticeInvalidValue);
        return Vec::new();
    }
    let prompt = state.composer.take();
    if prompt.is_empty() {
        state.set_notice(Text::NoticeStashEmpty);
        return Vec::new();
    }
    state.settings.stashes.insert(name.to_owned(), prompt);
    state.set_notice(Text::NoticeStashSaved);
    vec![Effect::Extra(EffectExt::SaveSettings(Box::new(
        state.settings.clone(),
    )))]
}

fn save_rules(state: &mut AppState, key: &str, raw: &str) -> Vec<Effect> {
    let _ = key;
    let Ok(rules) = serde_json::from_str::<serde_json::Value>(raw) else {
        state.set_notice(Text::NoticeInvalidValue);
        return Vec::new();
    };
    if !rules.is_array() {
        state.set_notice(Text::NoticeInvalidValue);
        return Vec::new();
    }
    let Some(session_id) = active_session_id(state) else {
        return Vec::new();
    };
    vec![Effect::Extra(EffectExt::SavePermissionRules {
        session_id,
        rules,
    })]
}

/// 搜索命中数量（测试辅助）。
pub fn search_hits(state: &AppState, query: &str) -> Vec<SearchMatch> {
    search_transcript(state, query)
}
