//! T2/T3 slash 命令与单行输入提交入口。

use oc_client::TranscriptItem;

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::keys_extra::{open_checkpoints, open_inbox, open_panel};
use super::keys_panels::{active_session_id, lease_or_notice};
use super::modal::{Overlay, PanelKind, PromptPurpose, PromptState};
use super::search::search_transcript;
use super::state::AppState;
use crate::i18n::Text;

/// 尝试执行 T2/T3 扩展命令；未识别返回 `None`。
pub(super) fn submit_prompt(
    state: &mut AppState,
    prompt: super::modal::PromptState,
) -> Vec<Effect> {
    super::commands_prompt::submit_prompt(state, prompt)
}

/// 尝试执行 T2/T3 扩展命令；未识别返回 `None`。
pub fn execute(state: &mut AppState, name: &str, args: &str) -> Option<Vec<Effect>> {
    let args = args.trim();
    let effects = match name {
        "inbox" => open_inbox(state),
        "rewind" => open_checkpoints(state),
        "checkpoint" => create_checkpoint(state, args),
        "fork" => fork_session(state, args),
        "resume" => open_session_picker(state),
        "search" => search_command(state, args),
        "copy" => copy_command(state, args),
        "todo" => open_panel(state, PanelKind::Todo),
        "tasks" => open_panel(state, PanelKind::Tasks),
        "bg" => open_panel(state, PanelKind::Background),
        "cron" => open_panel(state, PanelKind::Cron),
        "subagents" => open_panel(state, PanelKind::Subagents),
        "team" => team_command(state),
        "goal" => goal_command(state, args),
        "rules" => load_rules(state),
        "settings" => open_settings(state),
        "terminal" => terminal_command(state, args),
        "attach" => attach_command(state, args),
        "vim" => toggle_vim(state),
        "cd" => cd_command(state, args),
        "statusline" => open_statusline(state),
        "btw" => btw_command(state, args),
        other => {
            if let Some(effects) = super::commands_extras::execute(state, other, args) {
                return Some(effects);
            }
            return super::commands_catalog::execute(state, other, args);
        }
    };
    Some(effects)
}

fn btw_command(state: &mut AppState, args: &str) -> Vec<Effect> {
    let question = args.trim();
    if question.is_empty() {
        state.overlay = Some(Overlay::Prompt(PromptState::new(
            PromptPurpose::SideQuestion,
            Text::PromptSideQuestion,
            String::new(),
        )));
        return Vec::new();
    }
    submit_side_question(state, question)
}

/// 提交一次侧问；不写入消息队列，也不修改当前转录。
pub(crate) fn submit_side_question(state: &mut AppState, question: &str) -> Vec<Effect> {
    let question = question.trim();
    if question.is_empty() {
        state.set_notice(Text::NoticeInvalidValue);
        return Vec::new();
    }
    let Some(session_id) = active_session_id(state) else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    let Some(lease_epoch) = lease_or_notice(state) else {
        return Vec::new();
    };
    state.overlay = Some(Overlay::SideQuestion(
        super::side_question::SideQuestionView::new(question),
    ));
    vec![Effect::Extra(EffectExt::SideQuestion {
        session_id,
        lease_epoch,
        question: question.to_owned(),
    })]
}

fn open_statusline(state: &mut AppState) -> Vec<Effect> {
    state.overlay = Some(Overlay::Statusline {
        items: super::status_line::resolve_items(&state.settings.status_line),
        selected: 0,
    });
    Vec::new()
}

fn team_command(state: &mut AppState) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    vec![Effect::Extra(EffectExt::LoadTeam {
        session_id: active.session.id.clone(),
    })]
}

/// `/cd [path]`：省略路径时打开单行输入；提供时直接校验并切换会话工作目录。
fn cd_command(state: &mut AppState, args: &str) -> Vec<Effect> {
    if args.is_empty() {
        state.overlay = Some(Overlay::Prompt(PromptState::new(
            PromptPurpose::ChangeCwd,
            Text::PromptCwd,
            String::new(),
        )));
        return Vec::new();
    }
    super::commands_prompt::change_cwd(state, args)
}

fn open_session_picker(state: &mut AppState) -> Vec<Effect> {
    if state.sessions.is_empty() {
        state.set_notice(Text::NoSessions);
        return Vec::new();
    }
    state.overlay = Some(Overlay::SessionPicker {
        query: String::new(),
        selected: 0,
    });
    Vec::new()
}

fn create_checkpoint(state: &mut AppState, label: &str) -> Vec<Effect> {
    let Some(session_id) = active_session_id(state) else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    let Some(lease_epoch) = lease_or_notice(state) else {
        return Vec::new();
    };
    vec![Effect::Extra(EffectExt::CreateCheckpoint {
        session_id,
        lease_epoch,
        label: (!label.is_empty()).then(|| label.to_owned()),
    })]
}

fn fork_session(state: &mut AppState, title: &str) -> Vec<Effect> {
    let Some(session_id) = active_session_id(state) else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    let Some(lease_epoch) = lease_or_notice(state) else {
        return Vec::new();
    };
    vec![Effect::Extra(EffectExt::ForkSession {
        session_id,
        lease_epoch,
        title: (!title.is_empty()).then(|| title.to_owned()),
    })]
}

pub(crate) fn search_command(state: &mut AppState, query: &str) -> Vec<Effect> {
    if query.is_empty() {
        state.overlay = Some(Overlay::Prompt(PromptState::new(
            PromptPurpose::SearchTranscript,
            Text::PromptSearch,
            String::new(),
        )));
        return Vec::new();
    }
    let matches = search_transcript(state, query);
    if matches.is_empty() {
        state.set_notice(Text::NoticeSearchNoMatch);
        return Vec::new();
    }
    state.overlay = Some(Overlay::Search {
        query: query.to_owned(),
        matches,
        selected: 0,
    });
    Vec::new()
}

fn copy_command(state: &mut AppState, args: &str) -> Vec<Effect> {
    let args = args.trim().trim_start_matches("--");
    if args == "all" {
        return match super::commands_catalog::transcript_markdown(state) {
            Some(text) => {
                state.set_notice(Text::NoticeCopied);
                vec![Effect::Extra(EffectExt::CopyText(text))]
            }
            None => {
                state.set_notice(Text::NoticeNothingToCopy);
                Vec::new()
            }
        };
    }
    let Some(active) = state.active.as_ref() else {
        return Vec::new();
    };
    let last_assistant = active
        .projection
        .transcript
        .iter()
        .rev()
        .find_map(|item| match item {
            TranscriptItem::Assistant { content, .. } if !content.is_empty() => {
                Some(content.clone())
            }
            _ => None,
        });
    let Some(content) = last_assistant else {
        state.set_notice(Text::NoticeNothingToCopy);
        return Vec::new();
    };
    let text = if args == "code" {
        match last_code_block(&content) {
            Some(code) => code,
            None => {
                state.set_notice(Text::NoticeNothingToCopy);
                return Vec::new();
            }
        }
    } else {
        content
    };
    state.set_notice(Text::NoticeCopied);
    vec![Effect::Extra(EffectExt::CopyText(text))]
}

/// 提取文本中最后一个围栏代码块内容。
pub fn last_code_block(text: &str) -> Option<String> {
    let mut blocks = Vec::new();
    let mut current: Option<Vec<&str>> = None;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            match current.take() {
                Some(lines) => blocks.push(lines.join("\n")),
                None => current = Some(Vec::new()),
            }
            continue;
        }
        if let Some(lines) = current.as_mut() {
            lines.push(line);
        }
    }
    blocks.pop()
}

pub(crate) fn goal_command(state: &mut AppState, args: &str) -> Vec<Effect> {
    let Some(session_id) = active_session_id(state) else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    if args.is_empty() || args == "show" {
        return open_panel(state, PanelKind::Goal);
    }
    let Some(lease_epoch) = lease_or_notice(state) else {
        return Vec::new();
    };
    let ext = match args {
        "pause" => EffectExt::GoalPause {
            session_id,
            lease_epoch,
        },
        "resume" => EffectExt::GoalResume {
            session_id,
            lease_epoch,
        },
        "clear" => EffectExt::GoalClear {
            session_id,
            lease_epoch,
        },
        objective => EffectExt::GoalSet {
            session_id,
            lease_epoch,
            objective: objective.to_owned(),
        },
    };
    vec![Effect::Extra(ext)]
}

fn load_rules(state: &mut AppState) -> Vec<Effect> {
    let Some(session_id) = active_session_id(state) else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    state.overlay = Some(Overlay::Rules { selected: 0 });
    vec![Effect::Extra(EffectExt::LoadPermissionRules { session_id })]
}

fn open_settings(state: &mut AppState) -> Vec<Effect> {
    state.overlay = Some(Overlay::Settings {
        tab: super::modal::SettingsTab::Local,
        selected: 0,
    });
    Vec::new()
}

fn terminal_command(state: &mut AppState, args: &str) -> Vec<Effect> {
    state.overlay = Some(Overlay::Terminal);
    let Some(session_id) = active_session_id(state) else {
        return vec![super::update_extra::spawn_terminal_effect(state, None)];
    };
    if !args.is_empty() {
        return vec![super::update_extra::spawn_terminal_effect(
            state,
            Some(args.to_owned()),
        )];
    }
    vec![Effect::Extra(EffectExt::TerminalList { session_id })]
}

fn attach_command(state: &mut AppState, args: &str) -> Vec<Effect> {
    if args.is_empty() {
        state.set_notice(Text::NoticeInvalidValue);
        return Vec::new();
    }
    vec![Effect::Extra(EffectExt::AttachFile {
        path: args.to_owned(),
    })]
}

fn toggle_vim(state: &mut AppState) -> Vec<Effect> {
    state.settings.vim_mode = !state.settings.vim_mode;
    if state.settings.vim_mode {
        state.set_notice(Text::NoticeVimOn);
    } else {
        state.vim.reset();
        state.set_notice(Text::NoticeVimOff);
    }
    vec![Effect::Extra(EffectExt::SaveSettings(Box::new(
        state.settings.clone(),
    )))]
}
