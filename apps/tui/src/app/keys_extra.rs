//! T2/T3 浮层与全局动作键位：Inbox、检查点、搜索、面板、主题、规则、输出。

use crossterm::event::{KeyCode, KeyEvent};

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::keymap::KeyAction;
use super::keys_panels::{active_session_id, lease_or_notice};
use super::modal::{Overlay, PanelKind, PromptPurpose, PromptState};
use super::state::AppState;
use crate::i18n::Text;
use crate::theme::ThemeMode;

/// 执行全局键位动作。
pub fn handle_action(state: &mut AppState, action: KeyAction) -> Vec<Effect> {
    match action {
        KeyAction::Palette => {
            state.overlay = Some(Overlay::CommandPalette {
                query: String::new(),
                selected: 0,
            });
            Vec::new()
        }
        KeyAction::Transcript => {
            state.overlay = Some(Overlay::Transcript { scroll: 0 });
            Vec::new()
        }
        KeyAction::ToggleSidebar => {
            state.sidebar_collapsed = !state.sidebar_collapsed;
            Vec::new()
        }
        KeyAction::ClearNotice => {
            state.notice = None;
            Vec::new()
        }
        KeyAction::Search => open_prompt(
            state,
            PromptPurpose::SearchTranscript,
            Text::PromptSearch,
            String::new(),
        ),
        KeyAction::Inbox => open_inbox(state),
        KeyAction::Settings => open_settings(state),
        KeyAction::ThemePicker => open_theme_picker(state),
        KeyAction::Checkpoints => open_checkpoints(state),
        KeyAction::HistorySearch => super::keys_history::open(state),
        KeyAction::Editor => super::editor::open_editor(state),
        KeyAction::Stash => super::commands_extras::save_or_pop_stash(state),
    }
}

/// 打开 Inbox 面板并加载队列。
pub fn open_inbox(state: &mut AppState) -> Vec<Effect> {
    let Some(session_id) = active_session_id(state) else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    state.overlay = Some(Overlay::Inbox { selected: 0 });
    vec![Effect::Extra(EffectExt::LoadInbox(session_id))]
}

/// 打开检查点选择器并加载列表。
pub fn open_checkpoints(state: &mut AppState) -> Vec<Effect> {
    let Some(session_id) = active_session_id(state) else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    state.overlay = Some(Overlay::Checkpoints { selected: 0 });
    vec![Effect::Extra(EffectExt::LoadCheckpoints(session_id))]
}

/// 打开主题选择器。
pub fn open_theme_picker(state: &mut AppState) -> Vec<Effect> {
    let selected = ThemeMode::ALL
        .iter()
        .position(|mode| *mode == state.theme)
        .unwrap_or(0);
    state.overlay = Some(Overlay::ThemePicker { selected });
    Vec::new()
}

/// 打开设置页（默认本地标签）。
pub fn open_settings(state: &mut AppState) -> Vec<Effect> {
    state.overlay = Some(Overlay::Settings {
        tab: super::modal::SettingsTab::Local,
        selected: 0,
    });
    Vec::new()
}

/// 打开会话面板并加载数据。
pub fn open_panel(state: &mut AppState, kind: PanelKind) -> Vec<Effect> {
    let Some(session_id) = active_session_id(state) else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    state.overlay = Some(Overlay::Panel { kind, selected: 0 });
    let ext = match kind {
        PanelKind::Worktrees => EffectExt::LoadWorktrees { session_id },
        _ => EffectExt::LoadPanels(session_id),
    };
    vec![Effect::Extra(ext)]
}

/// 打开单行输入浮层。
pub fn open_prompt(
    state: &mut AppState,
    purpose: PromptPurpose,
    title: Text,
    value: String,
) -> Vec<Effect> {
    state.overlay = Some(Overlay::Prompt(PromptState::new(purpose, title, value)));
    Vec::new()
}

/// 处理新增浮层的按键；未命中返回 `None`。
pub fn handle_overlay_extra(
    state: &mut AppState,
    key: KeyEvent,
    overlay: Overlay,
) -> Option<Vec<Effect>> {
    match overlay {
        Overlay::Inbox { selected } => Some(handle_inbox(state, key, selected)),
        Overlay::Checkpoints { selected } => Some(handle_checkpoints(state, key, selected)),
        Overlay::CheckpointPreview { preview, selected } => {
            Some(handle_checkpoint_preview(state, key, preview, selected))
        }
        Overlay::Search {
            query,
            matches,
            selected,
        } => Some(super::keys_panels::handle_search(
            state, key, query, matches, selected,
        )),
        Overlay::Panel { kind, selected } => {
            Some(super::keys_panels::handle_panel(state, key, kind, selected))
        }
        Overlay::ThemePicker { selected } => {
            Some(super::keys_theme::handle_theme_picker(state, key, selected))
        }
        Overlay::Rules { selected } => Some(super::keys_rules::handle_rules(state, key, selected)),
        Overlay::TextOutput {
            title,
            lines,
            scroll,
        } => Some(super::keys_panels::handle_text_output(
            state, key, title, lines, scroll,
        )),
        Overlay::Settings { tab, selected } => Some(super::keys_settings::handle_settings(
            state, key, tab, selected,
        )),
        Overlay::Prompt(prompt) => Some(super::keys_settings::handle_prompt(state, key, prompt)),
        Overlay::Terminal => Some(super::keys_settings::handle_terminal(state, key)),
        Overlay::Statusline { items, selected } => Some(super::keys_statusline::handle_statusline(
            state, key, items, selected,
        )),
        Overlay::Backtrack { selected } => Some(super::keys_backtrack::handle_backtrack(
            state, key, selected,
        )),
        Overlay::Catalog { kind, selected } => Some(super::keys_catalog::handle_catalog(
            state, key, kind, selected,
        )),
        Overlay::Diff(view) => Some(super::keys_diff::handle_diff(state, key, view)),
        Overlay::Timeline { selected } => {
            Some(super::keys_timeline::handle_timeline(state, key, selected))
        }
        Overlay::DeleteConfirm(confirm) => Some(super::keys_confirm::handle_delete_confirm(
            state, key, confirm,
        )),
        Overlay::Hooks(view) => Some(super::keys_hooks::handle_hooks(state, key, view)),
        Overlay::ShellOutput(view) => Some(handle_shell_output(state, key, view)),
        Overlay::SideQuestion(view) => Some(handle_side_question(state, key, view)),
        Overlay::ImagePreview => Some(handle_image_preview(state, key)),
        Overlay::Health(_) | Overlay::Usage(_) | Overlay::Context(_) => {
            Some(handle_info_overlay(state, key))
        }
        Overlay::Help
        | Overlay::CommandPalette { .. }
        | Overlay::SessionPicker { .. }
        | Overlay::ModelPicker { .. }
        | Overlay::ModePicker { .. }
        | Overlay::AgentPicker { .. }
        | Overlay::Approval { .. }
        | Overlay::Question(_)
        | Overlay::Conflict { .. }
        | Overlay::RawTranscript { .. }
        | Overlay::HistorySearch { .. }
        | Overlay::StopConfirm(_)
        | Overlay::Transcript { .. } => None,
    }
}

/// 只读信息浮层（诊断/用量/上下文/Hooks）只响应关闭键（Esc / q / Enter）。
fn handle_info_overlay(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if matches!(key.code, KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter) {
        state.overlay = None;
    }
    Vec::new()
}

fn handle_shell_output(
    state: &mut AppState,
    key: KeyEvent,
    mut view: super::shell::ShellOutputView,
) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => {
            state.overlay = None;
            return Vec::new();
        }
        KeyCode::Char('c') => {
            state.set_notice(Text::NoticeCopied);
            return vec![Effect::Extra(EffectExt::CopyText(view.output.clone()))];
        }
        KeyCode::Up | KeyCode::Char('k') => view.scroll = view.scroll.saturating_sub(1),
        KeyCode::Down | KeyCode::Char('j') => view.scroll = view.scroll.saturating_add(1),
        KeyCode::PageUp => view.scroll = view.scroll.saturating_sub(12),
        KeyCode::PageDown => view.scroll = view.scroll.saturating_add(12),
        KeyCode::Home => view.scroll = 0,
        KeyCode::End => view.scroll = usize::MAX,
        _ => {}
    }
    state.overlay = Some(Overlay::ShellOutput(view));
    Vec::new()
}

fn handle_side_question(
    state: &mut AppState,
    key: KeyEvent,
    mut view: super::side_question::SideQuestionView,
) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => {
            state.overlay = None;
            return Vec::new();
        }
        KeyCode::Char('c') => {
            if let Some(answer) = view.answer.clone() {
                state.set_notice(Text::NoticeCopied);
                return vec![Effect::Extra(EffectExt::CopyText(answer))];
            }
        }
        KeyCode::Up | KeyCode::Char('k') => view.scroll = view.scroll.saturating_sub(1),
        KeyCode::Down | KeyCode::Char('j') => view.scroll = view.scroll.saturating_add(1),
        KeyCode::PageUp => view.scroll = view.scroll.saturating_sub(12),
        KeyCode::PageDown => view.scroll = view.scroll.saturating_add(12),
        KeyCode::Home => view.scroll = 0,
        KeyCode::End => view.scroll = usize::MAX,
        _ => {}
    }
    state.overlay = Some(Overlay::SideQuestion(view));
    Vec::new()
}

fn handle_image_preview(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => {
            super::image_preview::close_preview(state);
            return Vec::new();
        }
        KeyCode::Left | KeyCode::Char('h') => {
            if let Err(error) = super::image_preview::navigate_preview(state, -1) {
                state.set_notice(crate::i18n::LocalizedText::failure(
                    Text::CtxPreviewImage,
                    error.to_string(),
                ));
            }
        }
        KeyCode::Right | KeyCode::Char('l') => {
            if let Err(error) = super::image_preview::navigate_preview(state, 1) {
                state.set_notice(crate::i18n::LocalizedText::failure(
                    Text::CtxPreviewImage,
                    error.to_string(),
                ));
            }
        }
        _ => {}
    }
    if state.image_preview.is_some() {
        state.overlay = Some(Overlay::ImagePreview);
    }
    Vec::new()
}

fn handle_inbox(state: &mut AppState, key: KeyEvent, mut selected: usize) -> Vec<Effect> {
    let count = super::keys_panels::inbox_len(state);
    match key.code {
        KeyCode::Esc => {
            state.overlay = None;
            return Vec::new();
        }
        KeyCode::Up => selected = selected.saturating_sub(1),
        KeyCode::Down => selected = (selected + 1).min(count.saturating_sub(1)),
        KeyCode::Char('e') => return inbox_edit(state, selected),
        KeyCode::Char('x') | KeyCode::Delete => return inbox_op(state, selected, InboxOp::Cancel),
        KeyCode::Char('s') => return inbox_op(state, selected, InboxOp::Steer),
        KeyCode::Enter | KeyCode::Char('!') => {
            return inbox_op(state, selected, InboxOp::SendNow);
        }
        KeyCode::Char('J') => return inbox_move(state, selected, true),
        KeyCode::Char('K') => return inbox_move(state, selected, false),
        KeyCode::Char('r') => {
            let Some(session_id) = active_session_id(state) else {
                return Vec::new();
            };
            let Some(lease_epoch) = lease_or_notice(state) else {
                return Vec::new();
            };
            state.overlay = Some(Overlay::Inbox { selected });
            return vec![Effect::Extra(EffectExt::InboxResume {
                session_id,
                lease_epoch,
            })];
        }
        _ => {}
    }
    state.overlay = Some(Overlay::Inbox { selected });
    Vec::new()
}

#[derive(Clone, Copy)]
enum InboxOp {
    Cancel,
    Steer,
    SendNow,
}

fn inbox_edit(state: &mut AppState, selected: usize) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        return Vec::new();
    };
    let Some(item) = active.inbox.get(selected).cloned() else {
        return Vec::new();
    };
    state.inbox_edit = Some(item.id.clone());
    state.composer.set_text(item.content);
    state.overlay = None;
    state.set_notice(Text::NoticeInboxEditLoaded);
    Vec::new()
}

fn inbox_op(state: &mut AppState, selected: usize, op: InboxOp) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        return Vec::new();
    };
    let Some(item_id) = active.inbox.get(selected).map(|item| item.id.clone()) else {
        return Vec::new();
    };
    let Some(session_id) = active_session_id(state) else {
        return Vec::new();
    };
    let Some(lease_epoch) = lease_or_notice(state) else {
        return Vec::new();
    };
    let ext = match op {
        InboxOp::Cancel => EffectExt::InboxCancel {
            session_id,
            lease_epoch,
            item_id,
        },
        InboxOp::Steer => EffectExt::InboxSteer {
            session_id,
            lease_epoch,
            item_id,
        },
        InboxOp::SendNow => EffectExt::InboxSendNow {
            session_id,
            lease_epoch,
            item_id,
        },
    };
    state.overlay = Some(Overlay::Inbox { selected });
    vec![Effect::Extra(ext)]
}

fn inbox_move(state: &mut AppState, selected: usize, down: bool) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        return Vec::new();
    };
    let mut ids: Vec<String> = active.inbox.iter().map(|item| item.id.clone()).collect();
    if selected >= ids.len() {
        return Vec::new();
    }
    let target = if down {
        selected + 1
    } else {
        match selected.checked_sub(1) {
            Some(index) => index,
            None => return Vec::new(),
        }
    };
    if target >= ids.len() {
        return Vec::new();
    }
    ids.swap(selected, target);
    let Some(session_id) = active_session_id(state) else {
        return Vec::new();
    };
    let Some(lease_epoch) = lease_or_notice(state) else {
        return Vec::new();
    };
    state.overlay = Some(Overlay::Inbox { selected: target });
    vec![Effect::Extra(EffectExt::InboxReorder {
        session_id,
        lease_epoch,
        item_ids: ids,
    })]
}

fn handle_checkpoints(state: &mut AppState, key: KeyEvent, mut selected: usize) -> Vec<Effect> {
    let count = state.checkpoints.len();
    match key.code {
        KeyCode::Esc => {
            state.overlay = None;
            return Vec::new();
        }
        KeyCode::Up => selected = selected.saturating_sub(1),
        KeyCode::Down => selected = (selected + 1).min(count.saturating_sub(1)),
        KeyCode::Enter => {
            let Some(checkpoint) = state.checkpoints.get(selected) else {
                return Vec::new();
            };
            let Some(session_id) = active_session_id(state) else {
                return Vec::new();
            };
            let checkpoint_id = checkpoint.id.clone();
            state.overlay = Some(Overlay::Checkpoints { selected });
            return vec![Effect::Extra(EffectExt::PreviewCheckpoint {
                session_id,
                checkpoint_id,
            })];
        }
        _ => {}
    }
    state.overlay = Some(Overlay::Checkpoints { selected });
    Vec::new()
}

fn handle_checkpoint_preview(
    state: &mut AppState,
    key: KeyEvent,
    preview: Box<oc_protocol::CheckpointPreview>,
    mut selected: usize,
) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc => {
            state.overlay = Some(Overlay::Checkpoints { selected: 0 });
            return Vec::new();
        }
        KeyCode::Up => selected = selected.saturating_sub(1),
        KeyCode::Down => selected = (selected + 1).min(2),
        KeyCode::Enter => {
            if selected == 2 {
                state.overlay = None;
                return Vec::new();
            }
            let Some(session_id) = active_session_id(state) else {
                return Vec::new();
            };
            let Some(lease_epoch) = lease_or_notice(state) else {
                return Vec::new();
            };
            let checkpoint_id = preview.checkpoint.id.clone();
            let (restore_conversation, restore_workspace, restore_todos) = if selected == 0 {
                (true, true, true)
            } else {
                (true, false, false)
            };
            state.overlay = Some(Overlay::CheckpointPreview {
                preview: preview.clone(),
                selected,
            });
            return vec![Effect::Extra(EffectExt::RestoreCheckpoint {
                session_id,
                lease_epoch,
                checkpoint_id,
                restore_conversation,
                restore_workspace,
                restore_todos,
            })];
        }
        _ => {}
    }
    state.overlay = Some(Overlay::CheckpointPreview { preview, selected });
    Vec::new()
}
