//! 提问浮层渲染：多题选择、自定义答案与补充说明。
//!
//! 职责边界：只把 [`QuestionForm`] 的当前状态投影为终端行，不修改状态。
//! 键位与提交逻辑位于 `app::keys_question`，二者仅通过表单数据结构耦合。

use ratatui::Frame;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use crate::app::state::{AppState, QuestionFocus, QuestionForm};
use crate::i18n::{Locale, Text, text};
use crate::theme::Palette;
use crate::ui::text::{ELLIPSIS, POINTER_ACTIVE, POINTER_NONE, truncate, wrap_text};

use super::overlay::{popup, render_popup, selected_style};

/// 选项选中记号。
const MARK_CHECKED: &str = "●";
/// 选项未选中记号。
const MARK_UNCHECKED: &str = "○";
/// 标题最多展示行数。
const TITLE_MAX_LINES: usize = 2;
/// 描述最多展示行数。
const DESCRIPTION_MAX_LINES: usize = 2;
/// 提问浮层宽度。
const POPUP_WIDTH: u16 = 78;
/// 提问浮层高度。
const POPUP_HEIGHT: u16 = 20;

/// 绘制提问浮层。
pub(super) fn draw_question(
    frame: &mut Frame,
    state: &AppState,
    form: &QuestionForm,
    palette: Palette,
) {
    let area = popup(frame.area(), POPUP_WIDTH, POPUP_HEIGHT);
    let max_width = area.width.saturating_sub(4) as usize;
    let title = text(state.locale, Text::QuestionTitle);
    let mut lines = Vec::new();
    let Some(question) = form.question.questions.get(form.current) else {
        render_popup(frame, area, title, lines, palette);
        return;
    };
    lines.push(Line::from(Span::styled(
        format!(
            "{}/{} · {}",
            form.current + 1,
            form.question.questions.len(),
            selection_mode_text(question, state.locale)
        ),
        Style::default().fg(palette.muted),
    )));
    push_wrapped(
        &mut lines,
        &question.title,
        max_width,
        TITLE_MAX_LINES,
        palette.fg,
        Modifier::BOLD,
    );
    if !question.description.is_empty() {
        push_wrapped(
            &mut lines,
            &question.description,
            max_width,
            DESCRIPTION_MAX_LINES,
            palette.muted,
            Modifier::empty(),
        );
    }
    push_options(&mut lines, state, form, question, max_width, palette);
    push_custom(&mut lines, state, form, palette);
    push_footer(&mut lines, state, form, palette);
    render_popup(frame, area, title, lines, palette);
}

/// 追加自动换行文本，超出 `max_lines` 的部分丢弃。
fn push_wrapped(
    lines: &mut Vec<Line<'_>>,
    body: &str,
    max_width: usize,
    max_lines: usize,
    color: Color,
    modifier: Modifier,
) {
    for part in wrap_text(body, max_width).into_iter().take(max_lines) {
        lines.push(Line::from(Span::styled(
            part,
            Style::default().fg(color).add_modifier(modifier),
        )));
    }
}

/// 追加当前题目的选项列表。
fn push_options(
    lines: &mut Vec<Line<'_>>,
    state: &AppState,
    form: &QuestionForm,
    question: &oc_protocol::AskQuestionItem,
    max_width: usize,
    palette: Palette,
) {
    let selected: Vec<usize> = form
        .selections
        .get(form.current)
        .cloned()
        .unwrap_or_default();
    for (index, option) in question.option_items.iter().enumerate() {
        let checked = selected.contains(&index);
        let mark = if checked {
            MARK_CHECKED
        } else {
            MARK_UNCHECKED
        };
        let cursor = form.focus == QuestionFocus::Options && index == form.option_cursor;
        let marker = if cursor { POINTER_ACTIVE } else { POINTER_NONE };
        let label = if option.recommended {
            format!(
                "{}{}",
                option.title,
                text(state.locale, Text::QuestionRecommended)
            )
        } else {
            option.title.clone()
        };
        let body = truncate(
            &format!("{marker}{mark} {label}  {}", option.content),
            max_width,
            ELLIPSIS,
        );
        let style = if cursor {
            selected_style(palette, true)
        } else {
            Style::default().fg(palette.fg)
        };
        lines.push(Line::from(Span::styled(body, style)));
    }
}

/// 追加自定义答案行。
fn push_custom(lines: &mut Vec<Line<'_>>, state: &AppState, form: &QuestionForm, palette: Palette) {
    let custom = form.custom.get(form.current).cloned().unwrap_or_default();
    let focused = form.focus == QuestionFocus::Custom;
    let style = if focused {
        selected_style(palette, true)
    } else {
        Style::default().fg(palette.muted)
    };
    let placeholder = if custom.is_empty() && !focused {
        text(state.locale, Text::QuestionCustomPlaceholder)
    } else {
        ""
    };
    let prefix = text(state.locale, Text::QuestionCustomPrefix);
    lines.push(Line::from(Span::styled(
        format!("{prefix}{placeholder}{custom}"),
        style,
    )));
}

/// 追加底部提示或补充说明输入行。
fn push_footer(lines: &mut Vec<Line<'_>>, state: &AppState, form: &QuestionForm, palette: Palette) {
    if form.focus == QuestionFocus::Supplement {
        let prefix = text(state.locale, Text::QuestionSupplementPrefix);
        lines.push(Line::from(Span::styled(
            format!("{prefix}{}", form.supplement),
            selected_style(palette, true),
        )));
        return;
    }
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::QuestionFooterHint),
        Style::default().fg(palette.muted),
    )));
}

/// 返回选择模式的展示文案。
fn selection_mode_text(question: &oc_protocol::AskQuestionItem, locale: Locale) -> &'static str {
    use oc_protocol::QuestionSelectionMode;
    match question.selection_mode {
        QuestionSelectionMode::Single => text(locale, Text::QuestionModeSingle),
        QuestionSelectionMode::Multiple => text(locale, Text::QuestionModeMultiple),
    }
}
