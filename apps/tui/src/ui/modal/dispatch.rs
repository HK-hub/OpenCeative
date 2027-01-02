//! 模态浮层分发入口：把 [`Overlay`] 状态投影到对应渲染器。
//!
//! 分工：`dialog`（帮助/转录/审批/冲突）、`picker`（命令面板与选择器）、
//! `panel`（队列/检查点/搜索/会话面板）、`setting`（主题/规则/设置/输入/输出）、
//! `question`、`terminal`、`statusline`、`backtrack`、`catalog`。
//! 几何与样式原语集中在 `popup`。

use ratatui::Frame;

use crate::app::state::{AppState, Overlay};
use crate::theme::Palette;

use super::{
    backtrack, catalog, confirm, context, dialog, diff, health, hooks, image, panel, picker,
    question, setting, shell, side_question, statusline, terminal, timeline, usage,
};

/// 绘制当前浮层。
pub fn draw(frame: &mut Frame, state: &AppState, overlay: &Overlay, palette: Palette) {
    match overlay {
        Overlay::Help => dialog::draw_help(frame, state, palette),
        Overlay::Transcript { scroll } => dialog::draw_transcript(frame, state, *scroll, palette),
        Overlay::RawTranscript { scroll } => {
            dialog::draw_raw_transcript(frame, state, *scroll, palette)
        }
        Overlay::HistorySearch {
            query,
            matches,
            selected,
        } => picker::draw_history_search(frame, state, query, matches, *selected, palette),
        Overlay::CommandPalette { query, selected } => {
            picker::draw_command_palette(frame, state, query, *selected, palette);
        }
        Overlay::SessionPicker { query, selected } => {
            picker::draw_session_picker(frame, state, query, *selected, palette);
        }
        Overlay::ModelPicker { selected } => {
            picker::draw_model_picker(frame, state, *selected, palette);
        }
        Overlay::ModePicker { selected } => {
            picker::draw_mode_picker(frame, state, *selected, palette);
        }
        Overlay::AgentPicker { selected } => {
            picker::draw_agent_picker(frame, state, *selected, palette);
        }
        Overlay::Approval {
            approval,
            explain,
            selected,
        } => dialog::draw_approval(
            frame,
            state,
            approval,
            explain.as_deref(),
            *selected,
            palette,
        ),
        Overlay::Question(form) => question::draw_question(frame, state, form, palette),
        Overlay::Conflict {
            controller,
            selected,
        } => dialog::draw_conflict(frame, state, controller, *selected, palette),
        Overlay::Inbox { selected } => panel::draw_inbox(frame, state, *selected, palette),
        Overlay::Checkpoints { selected } => {
            panel::draw_checkpoints(frame, state, *selected, palette);
        }
        Overlay::CheckpointPreview { preview, selected } => {
            panel::draw_checkpoint_preview(frame, state, preview, *selected, palette);
        }
        Overlay::Search {
            query,
            matches,
            selected,
        } => panel::draw_search(frame, state, query, matches, *selected, palette),
        Overlay::Panel { kind, selected } => {
            panel::draw_panel(frame, state, *kind, *selected, palette);
        }
        Overlay::ThemePicker { selected } => {
            setting::draw_theme_picker(frame, state, *selected, palette);
        }
        Overlay::Rules { selected } => setting::draw_rules(frame, state, *selected, palette),
        Overlay::Settings { tab, selected } => {
            setting::draw_settings(frame, state, *tab, *selected, palette);
        }
        Overlay::Terminal => terminal::draw(frame, state, palette),
        Overlay::TextOutput {
            title,
            lines,
            scroll,
        } => setting::draw_text_output(frame, state, *title, lines, *scroll, palette),
        Overlay::Prompt(prompt) => setting::draw_prompt(frame, state, prompt, palette),
        Overlay::Statusline { items, selected } => {
            statusline::draw_statusline(frame, state, items, *selected, palette);
        }
        Overlay::Backtrack { selected } => {
            backtrack::draw_backtrack(frame, state, *selected, palette);
        }
        Overlay::Catalog { kind, selected } => {
            catalog::draw_catalog(frame, state, *kind, *selected, palette);
        }
        Overlay::Diff(view) => diff::draw_diff(frame, state, view, palette),
        Overlay::Health(result) => health::draw_health(frame, state, result, palette),
        Overlay::Usage(result) => usage::draw_usage(frame, state, result, palette),
        Overlay::Context(view) => context::draw_context(frame, state, view, palette),
        Overlay::Hooks(entries) => hooks::draw_hooks(frame, state, entries, palette),
        Overlay::Timeline { selected } => timeline::draw_timeline(frame, state, *selected, palette),
        Overlay::DeleteConfirm(dialog) => {
            confirm::draw_delete_confirm(frame, state, dialog, palette)
        }
        Overlay::StopConfirm(confirm) => confirm::draw_stop_confirm(frame, state, confirm, palette),
        Overlay::ShellOutput(view) => shell::draw_shell_output(frame, state, view, palette),
        Overlay::SideQuestion(view) => {
            side_question::draw_side_question(frame, state, view, palette)
        }
        Overlay::ImagePreview => {
            if let Some(preview) = state.image_preview.as_ref() {
                image::draw_image_preview(frame, state, preview, palette);
            }
        }
    }
}
