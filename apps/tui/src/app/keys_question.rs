//! 提问表单键位处理与回答构建。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use oc_protocol::{AskQuestionAnswer, QuestionSelectionMode};

use super::event::Effect;
use super::state::{AppState, Overlay, QuestionFocus, QuestionForm};
use crate::i18n::Text;

/// 处理提问表单中的一次按键。
pub fn handle_question_key(state: &mut AppState, form: QuestionForm, key: KeyEvent) -> Vec<Effect> {
    let total = form.question.questions.len();
    if total == 0 {
        state.overlay = None;
        return Vec::new();
    }
    match form.focus {
        QuestionFocus::Options => handle_options_key(state, form, key, total),
        QuestionFocus::Custom => handle_custom_key(state, form, key, total),
        QuestionFocus::Supplement => handle_supplement_key(state, form, key),
    }
}

fn handle_options_key(
    state: &mut AppState,
    mut form: QuestionForm,
    key: KeyEvent,
    total: usize,
) -> Vec<Effect> {
    let option_count = form.question.questions[form.current].option_items.len();
    match key.code {
        KeyCode::Esc => {
            state.overlay = None;
            return Vec::new();
        }
        KeyCode::Tab => form.focus = QuestionFocus::Custom,
        KeyCode::Up => form.option_cursor = form.option_cursor.saturating_sub(1),
        KeyCode::Down => {
            if option_count > 0 {
                form.option_cursor = (form.option_cursor + 1).min(option_count - 1);
            }
        }
        KeyCode::Char(' ') => toggle_option(&mut form),
        KeyCode::Enter => {
            let mode = form.question.questions[form.current].selection_mode;
            if mode == QuestionSelectionMode::Single && option_count > 0 {
                form.selections[form.current] =
                    vec![form.option_cursor.min(option_count.saturating_sub(1))];
            }
            return advance(state, form, total);
        }
        _ => {}
    }
    state.overlay = Some(Overlay::Question(form));
    Vec::new()
}

fn handle_custom_key(
    state: &mut AppState,
    mut form: QuestionForm,
    key: KeyEvent,
    total: usize,
) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc | KeyCode::Tab => form.focus = QuestionFocus::Options,
        KeyCode::Enter => return advance(state, form, total),
        KeyCode::Backspace => {
            if let Some(custom) = form.custom.get_mut(form.current) {
                custom.pop();
            }
        }
        KeyCode::Char(character)
            if !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
        {
            if let Some(custom) = form.custom.get_mut(form.current) {
                custom.push(character);
            }
        }
        _ => {}
    }
    state.overlay = Some(Overlay::Question(form));
    Vec::new()
}

fn handle_supplement_key(
    state: &mut AppState,
    mut form: QuestionForm,
    key: KeyEvent,
) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc => form.focus = QuestionFocus::Options,
        KeyCode::Enter => return submit_form(state, &form),
        KeyCode::Backspace => {
            form.supplement.pop();
        }
        KeyCode::Char(character)
            if !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
        {
            form.supplement.push(character);
        }
        _ => {}
    }
    state.overlay = Some(Overlay::Question(form));
    Vec::new()
}

fn toggle_option(form: &mut QuestionForm) {
    let question = &form.question.questions[form.current];
    if question.option_items.is_empty() {
        return;
    }
    let cursor = form.option_cursor.min(question.option_items.len() - 1);
    let selected = &mut form.selections[form.current];
    if let Some(position) = selected.iter().position(|index| *index == cursor) {
        selected.remove(position);
    } else if question.selection_mode == QuestionSelectionMode::Single {
        selected.clear();
        selected.push(cursor);
    } else {
        selected.push(cursor);
        selected.sort_unstable();
    }
}

fn advance(state: &mut AppState, mut form: QuestionForm, total: usize) -> Vec<Effect> {
    if form.current + 1 < total {
        form.current += 1;
        form.option_cursor = 0;
        form.focus = QuestionFocus::Options;
    } else {
        form.focus = QuestionFocus::Supplement;
    }
    state.overlay = Some(Overlay::Question(form));
    Vec::new()
}

fn submit_form(state: &mut AppState, form: &QuestionForm) -> Vec<Effect> {
    build_question_effects(state, form)
}

/// 构建回答并生成 `RespondQuestion` 副作用；无有效控制权时提示并关闭表单。
pub fn build_question_effects(state: &mut AppState, form: &QuestionForm) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        state.overlay = None;
        return Vec::new();
    };
    let Some(lease_epoch) = active.lease_epoch() else {
        state.overlay = None;
        state.set_notice(Text::NoticeReadOnlyAnswer);
        return Vec::new();
    };
    let session_id = active.session.id.clone();
    let answers = collect_answers(form);
    let supplement = form.supplement.trim();
    let supplement = (!supplement.is_empty()).then(|| supplement.to_owned());
    state.overlay = None;
    vec![Effect::RespondQuestion {
        session_id,
        question_id: form.question.id.clone(),
        lease_epoch,
        answers,
        supplement,
    }]
}

fn collect_answers(form: &QuestionForm) -> Vec<AskQuestionAnswer> {
    form.question
        .questions
        .iter()
        .enumerate()
        .map(|(index, question)| {
            let selected_option_ids = form
                .selections
                .get(index)
                .map(|selected| {
                    selected
                        .iter()
                        .filter_map(|option_index| {
                            question
                                .option_items
                                .get(*option_index)
                                .map(|option| option.id.clone())
                        })
                        .collect()
                })
                .unwrap_or_default();
            let custom = form
                .custom
                .get(index)
                .map(|value| value.trim())
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            AskQuestionAnswer {
                question_id: question.id.clone(),
                selected_option_ids,
                custom_answer: custom,
            }
        })
        .collect()
}
