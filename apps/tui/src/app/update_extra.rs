//! T2/T3 扩展事件 reducer：Inbox、检查点、面板、规则、配置、终端与附件。

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::event::AppEvent;
use super::modal::{
    DiffView, HooksView, Overlay, PanelKind, PromptPurpose, PromptState, StopConfirm,
};
use super::shell::ShellOutputView;
use super::state::AppState;
use super::terminal::TerminalTab;
use crate::i18n::{LocalizedText, Text};

/// 处理扩展事件；未识别的事件装箱返回给核心 reducer（避免大枚举按值返回）。
pub fn handle(state: &mut AppState, event: AppEvent) -> Result<Vec<Effect>, Box<AppEvent>> {
    let effects = match event {
        AppEvent::InboxLoaded { items, paused } => {
            if let Some(active) = state.active.as_mut() {
                active.inbox = items;
                active.inbox_paused = paused;
            }
            clamp_inbox_selection(state);
            Vec::new()
        }
        AppEvent::CheckpointsLoaded(list) => {
            state.checkpoints = list;
            if let Some(Overlay::Checkpoints { selected }) = state.overlay.as_mut() {
                *selected = (*selected).min(state.checkpoints.len().saturating_sub(1));
            } else {
                state.overlay = Some(Overlay::Checkpoints { selected: 0 });
            }
            Vec::new()
        }
        AppEvent::CheckpointPreviewed(preview) => {
            state.overlay = Some(Overlay::CheckpointPreview {
                preview,
                selected: 0,
            });
            Vec::new()
        }
        AppEvent::CheckpointRestored(_) => {
            state.overlay = None;
            state.set_notice(Text::NoticeCheckpointRestored);
            let Some(session_id) = state
                .active
                .as_ref()
                .map(|active| active.session.id.clone())
            else {
                return Ok(Vec::new());
            };
            vec![
                Effect::ResyncSession(session_id.clone()),
                Effect::Extra(EffectExt::LoadInbox(session_id.clone())),
                Effect::Extra(EffectExt::LoadPanels(session_id)),
            ]
        }
        AppEvent::SessionForked(session) => {
            state.set_notice(Text::NoticeForked);
            let session_id = session.id.clone();
            state.sessions.push(session);
            vec![
                Effect::LoadSessions,
                Effect::OpenSession {
                    session_id,
                    after_seq: 0,
                },
            ]
        }
        AppEvent::PanelsLoaded {
            todos,
            tasks,
            goal,
            crons,
            background,
        } => {
            state.panels.todos = todos;
            state.panels.tasks = tasks;
            state.panels.goal = goal;
            state.panels.crons = crons;
            state.panels.background = background;
            Vec::new()
        }
        AppEvent::GoalRefreshed(goal) => {
            state.panels.goal = goal;
            Vec::new()
        }
        AppEvent::CatalogLoaded { memories, triggers } => {
            state.catalog.memories = memories;
            state.catalog.triggers = triggers;
            Vec::new()
        }
        AppEvent::PromptsLoaded(templates) => {
            state.catalog.prompts = templates;
            Vec::new()
        }
        AppEvent::McpElicitationsLoaded(pending) => {
            state.catalog.elicitations = pending;
            Vec::new()
        }
        AppEvent::CatalogDetail { title, lines } => {
            state.overlay = Some(Overlay::TextOutput {
                title,
                lines,
                scroll: 0,
            });
            Vec::new()
        }
        AppEvent::GitDiffLoaded(result) => {
            state.overlay = Some(Overlay::Diff(DiffView::new(result)));
            Vec::new()
        }
        AppEvent::HealthLoaded(health) => {
            state.overlay = Some(Overlay::Health(health));
            Vec::new()
        }
        AppEvent::UsageLoaded(usage) => {
            state.overlay = Some(Overlay::Usage(usage));
            Vec::new()
        }
        AppEvent::ContextLoaded(view) => {
            state.overlay = Some(Overlay::Context(view));
            Vec::new()
        }
        AppEvent::HooksLoaded(entries) => {
            state.overlay = Some(Overlay::Hooks(HooksView::new(entries)));
            Vec::new()
        }
        AppEvent::TeamLoaded(members) => {
            state.panels.team = members;
            if state.panels.team.is_empty() {
                state.set_notice(Text::NoticeNoTeam);
                state.overlay = None;
            } else {
                state.overlay = Some(Overlay::Panel {
                    kind: PanelKind::Team,
                    selected: 0,
                });
            }
            Vec::new()
        }
        AppEvent::WorktreesLoaded(worktrees) => {
            state.panels.worktrees = worktrees;
            if let Some(Overlay::Panel {
                kind: PanelKind::Worktrees,
                selected,
            }) = state.overlay.as_mut()
            {
                *selected = (*selected).min(state.panels.worktrees.len().saturating_sub(1));
            }
            Vec::new()
        }
        AppEvent::StopTasksReady {
            session_id,
            background_ids,
            terminal_ids,
        } => {
            let active = state
                .active
                .as_ref()
                .is_some_and(|active| active.session.id == session_id);
            if !active {
                return Ok(Vec::new());
            }
            if background_ids.is_empty() && terminal_ids.is_empty() {
                state.set_notice(Text::NoticeNoStoppableTasks);
                state.overlay = None;
            } else {
                state.overlay = Some(Overlay::StopConfirm(StopConfirm {
                    session_id,
                    background_ids,
                    terminal_ids,
                }));
            }
            Vec::new()
        }
        AppEvent::ApprovalExplained {
            approval_id,
            explain,
        } => {
            if let Some(Overlay::Approval {
                approval,
                explain: slot,
                ..
            }) = state.overlay.as_mut()
                && approval.id == approval_id
            {
                *slot = Some(explain);
            }
            Vec::new()
        }
        AppEvent::BacktrackForked {
            session,
            restore_files,
        } => {
            state.pending_rewind = restore_files;
            let session_id = session.id.clone();
            state.sessions.push(session);
            vec![
                Effect::LoadSessions,
                Effect::OpenSession {
                    session_id,
                    after_seq: 0,
                },
            ]
        }
        AppEvent::PermissionRulesLoaded(rules) => {
            state.permission_rules = rules;
            match state.overlay.as_mut() {
                Some(Overlay::Rules { selected }) => {
                    let max = state.permission_rules.len().saturating_sub(1);
                    *selected = (*selected).min(max);
                }
                None => state.overlay = Some(Overlay::Rules { selected: 0 }),
                Some(_) => {}
            }
            Vec::new()
        }
        AppEvent::ConfigDefinitionsLoaded(definitions) => {
            state.config_definitions = definitions;
            Vec::new()
        }
        AppEvent::ConfigValueLoaded { key, value } => {
            let text = value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string());
            state.overlay = Some(Overlay::Prompt(PromptState::new(
                PromptPurpose::EditConfigValue { key },
                Text::PromptConfigValue,
                text,
            )));
            Vec::new()
        }
        AppEvent::TerminalsLoaded(sessions) => {
            state.terminal.tabs = sessions.into_iter().map(TerminalTab::new).collect();
            state.terminal.active = 0;
            if state.terminal.tabs.is_empty() && matches!(state.overlay, Some(Overlay::Terminal)) {
                vec![spawn_terminal_effect(state, None)]
            } else {
                Vec::new()
            }
        }
        AppEvent::TerminalSpawned(session) => {
            let terminal_id = session.id.clone();
            state.terminal.tabs.push(TerminalTab::new(session));
            state.terminal.active = state.terminal.tabs.len().saturating_sub(1);
            state.terminal.input_mode = true;
            vec![read_terminal_effect(&terminal_id, 0)]
        }
        AppEvent::TerminalOutput {
            terminal_id,
            data_base64,
            next_cursor,
            status,
            exit_code,
        } => {
            if let Some(index) = state.terminal.index_of(&terminal_id) {
                let tab = &mut state.terminal.tabs[index];
                if let Ok(bytes) = STANDARD.decode(data_base64)
                    && !bytes.is_empty()
                {
                    tab.received_output = true;
                    tab.parser.process(&bytes);
                }
                tab.cursor = next_cursor;
                tab.session.status = status;
                tab.session.exit_code = exit_code;
            }
            Vec::new()
        }
        AppEvent::TerminalResized(session) => {
            if let Some(index) = state.terminal.index_of(&session.id) {
                let tab = &mut state.terminal.tabs[index];
                tab.resize(session.cols, session.rows);
                tab.session = session;
            }
            Vec::new()
        }
        AppEvent::TerminalClosed(terminal_id) => {
            state.terminal.remove_tab(&terminal_id);
            state.set_notice(Text::NoticeTerminalClosed);
            Vec::new()
        }
        AppEvent::ShellFinished(result) => {
            let shell_id = result.shell_id.clone();
            let command = state
                .active_shell
                .take()
                .filter(|pending| pending.shell_id == shell_id)
                .map(|pending| pending.command)
                .unwrap_or_default();
            state.overlay = Some(Overlay::ShellOutput(ShellOutputView::new(command, result)));
            Vec::new()
        }
        AppEvent::ShellFailed { shell_id, message } => {
            if state
                .active_shell
                .as_ref()
                .is_some_and(|pending| pending.shell_id == shell_id)
            {
                state.active_shell = None;
            }
            state.set_notice(LocalizedText::failure(Text::CtxShellExecute, message));
            Vec::new()
        }
        AppEvent::ShellCancelAck {
            shell_id: _,
            cancel_requested,
        } => {
            if cancel_requested {
                state.set_notice(Text::NoticeShellCancelling);
            } else {
                state.set_notice(Text::NoticeShellNotRunning);
            }
            Vec::new()
        }
        AppEvent::SideQuestionLoaded { question, answer } => {
            if let Some(Overlay::SideQuestion(view)) = state.overlay.as_mut()
                && view.question == question
            {
                match answer {
                    Ok(answer) => {
                        view.answer = Some(answer);
                        view.error = None;
                    }
                    Err(error) => {
                        view.answer = None;
                        view.error = Some(error);
                    }
                }
            }
            Vec::new()
        }
        AppEvent::BackgroundOutputLoaded {
            content,
            lost_prefix,
            ..
        } => {
            let mut lines: Vec<String> = content.lines().map(str::to_owned).collect();
            if lost_prefix {
                lines.insert(0, "… earlier output lost …".to_owned());
            }
            state.overlay = Some(Overlay::TextOutput {
                title: Text::TextOutputTitle,
                lines,
                scroll: 0,
            });
            Vec::new()
        }
        AppEvent::AttachmentLoaded(attachment) => {
            state.composer.attachments.push(attachment);
            state.set_notice(Text::NoticeAttachmentAdded);
            Vec::new()
        }
        other => return Err(Box::new(other)),
    };
    Ok(effects)
}

fn clamp_inbox_selection(state: &mut AppState) {
    let count = state
        .active
        .as_ref()
        .map(|active| active.inbox.len())
        .unwrap_or(0);
    if let Some(Overlay::Inbox { selected }) = state.overlay.as_mut() {
        *selected = (*selected).min(count.saturating_sub(1));
    }
}

/// 构造“启动默认终端”效果。
pub fn spawn_terminal_effect(state: &AppState, command: Option<String>) -> Effect {
    let session_id = state
        .active
        .as_ref()
        .map(|active| active.session.id.clone())
        .unwrap_or_default();
    let (cols, rows) = state.terminal.view_size.get().unwrap_or((80, 24));
    Effect::Extra(EffectExt::TerminalSpawn {
        session_id,
        command,
        cols,
        rows,
    })
}

/// 构造“读取终端增量”效果。
pub fn read_terminal_effect(terminal_id: &str, after_cursor: u64) -> Effect {
    Effect::Extra(EffectExt::TerminalRead {
        terminal_id: terminal_id.to_owned(),
        after_cursor,
    })
}
