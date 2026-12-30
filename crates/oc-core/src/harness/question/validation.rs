//! 问题组与答案的结构化校验：限制规模、去重、选项存在性与单选约束。

use std::collections::{HashMap, HashSet};

use oc_protocol::{AskQuestionAnswer, AskQuestionItem, QuestionSelectionMode};

use super::constants::{
    MAX_CUSTOM_ANSWER_CHARS, MAX_OPTION_CONTENT_CHARS, MAX_OPTION_ID_CHARS, MAX_OPTION_TITLE_CHARS,
    MAX_OPTIONS_PER_QUESTION, MAX_QUESTION_DESCRIPTION_CHARS, MAX_QUESTION_ID_CHARS,
    MAX_QUESTION_TITLE_CHARS, MAX_QUESTIONS, MAX_SUPPLEMENT_CHARS,
};
use super::error::QuestionError;

/// 校验问题组定义：数量、标识唯一、标题/说明长度与选项约束。
pub fn validate_questions(questions: &[AskQuestionItem]) -> Result<(), QuestionError> {
    if questions.is_empty() {
        return Err(invalid_questions("至少需要 1 个问题"));
    }
    if questions.len() > MAX_QUESTIONS {
        return Err(invalid_questions(format!(
            "问题数量不能超过 {MAX_QUESTIONS} 个"
        )));
    }
    let mut question_ids = HashSet::new();
    for question in questions {
        validate_question(question)?;
        if !question_ids.insert(question.id.trim()) {
            return Err(invalid_questions(format!(
                "问题标识重复：{}",
                question.id.trim()
            )));
        }
    }
    Ok(())
}

/// 校验并规范化答案：每题恰好一次、选项存在、单选最多一项、自定义或选项至少其一。
pub fn validate_answers(
    questions: &[AskQuestionItem],
    answers: &[AskQuestionAnswer],
    supplement: Option<&str>,
) -> Result<(Vec<AskQuestionAnswer>, Option<String>), QuestionError> {
    if answers.len() != questions.len() {
        return Err(invalid_answers(format!(
            "需要回答全部 {} 个问题，实际收到 {} 个",
            questions.len(),
            answers.len()
        )));
    }
    let mut by_id: HashMap<&str, &AskQuestionAnswer> = HashMap::new();
    for answer in answers {
        let key = answer.question_id.trim();
        if by_id.insert(key, answer).is_some() {
            return Err(invalid_answers(format!("问题 {key} 被重复回答")));
        }
    }
    let mut normalized = Vec::with_capacity(questions.len());
    let mut used = HashSet::with_capacity(questions.len());
    for question in questions {
        let question_id = question.id.trim();
        let Some(answer) = by_id.get(question_id) else {
            return Err(invalid_answers(format!("问题 {question_id} 未回答")));
        };
        used.insert(question_id);
        normalized.push(normalize_answer(question, answer)?);
    }
    if by_id.keys().any(|key| !used.contains(*key)) {
        return Err(invalid_answers("回答包含未知问题标识"));
    }
    Ok((normalized, normalize_supplement(supplement)?))
}

fn validate_question(question: &AskQuestionItem) -> Result<(), QuestionError> {
    validate_identifier("问题", &question.id, MAX_QUESTION_ID_CHARS)?;
    validate_single_line("问题标题", &question.title, MAX_QUESTION_TITLE_CHARS)?;
    if question.description.chars().count() > MAX_QUESTION_DESCRIPTION_CHARS {
        return Err(invalid_questions(format!(
            "问题 {} 的说明不能超过 {MAX_QUESTION_DESCRIPTION_CHARS} 个字符",
            question.id.trim()
        )));
    }
    if question.option_items.len() > MAX_OPTIONS_PER_QUESTION {
        return Err(invalid_questions(format!(
            "问题 {} 的选项不能超过 {MAX_OPTIONS_PER_QUESTION} 个",
            question.id.trim()
        )));
    }
    let mut option_ids = HashSet::new();
    for option in &question.option_items {
        validate_identifier("选项", &option.id, MAX_OPTION_ID_CHARS)?;
        validate_single_line("选项标题", &option.title, MAX_OPTION_TITLE_CHARS)?;
        if option.content.chars().count() > MAX_OPTION_CONTENT_CHARS {
            return Err(invalid_questions(format!(
                "选项 {} 的说明不能超过 {MAX_OPTION_CONTENT_CHARS} 个字符",
                option.id.trim()
            )));
        }
        if !option_ids.insert(option.id.trim()) {
            return Err(invalid_questions(format!(
                "问题 {} 的选项标识重复：{}",
                question.id.trim(),
                option.id.trim()
            )));
        }
    }
    Ok(())
}

fn validate_identifier(kind: &str, value: &str, max_chars: usize) -> Result<(), QuestionError> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > max_chars
        || trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(invalid_questions(format!(
            "{kind}标识必须为 1..={max_chars} 个非空白字符"
        )));
    }
    Ok(())
}

fn validate_single_line(kind: &str, value: &str, max_chars: usize) -> Result<(), QuestionError> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > max_chars
        || trimmed.chars().any(char::is_control)
    {
        return Err(invalid_questions(format!(
            "{kind}必须为 1..={max_chars} 个字符且不能包含控制字符"
        )));
    }
    Ok(())
}

fn normalize_answer(
    question: &AskQuestionItem,
    answer: &AskQuestionAnswer,
) -> Result<AskQuestionAnswer, QuestionError> {
    let option_ids: Vec<&str> = question
        .option_items
        .iter()
        .map(|option| option.id.trim())
        .collect();
    let selected = normalize_selected(question, answer, &option_ids)?;
    if question.selection_mode == QuestionSelectionMode::Single && selected.len() > 1 {
        return Err(invalid_answers(format!(
            "问题 {} 为单选，最多只能选择 1 个选项",
            question.id.trim()
        )));
    }
    let custom = normalize_custom_answer(answer.custom_answer.as_deref())?;
    if selected.is_empty() && custom.is_none() {
        return Err(invalid_answers(format!(
            "问题 {} 至少需要选择一个选项或填写自定义答案",
            question.id.trim()
        )));
    }
    Ok(AskQuestionAnswer {
        question_id: question.id.trim().to_owned(),
        selected_option_ids: selected,
        custom_answer: custom,
    })
}

fn normalize_selected(
    question: &AskQuestionItem,
    answer: &AskQuestionAnswer,
    option_ids: &[&str],
) -> Result<Vec<String>, QuestionError> {
    let mut selected: Vec<String> = Vec::with_capacity(answer.selected_option_ids.len());
    for raw in &answer.selected_option_ids {
        let id = raw.trim();
        if !option_ids.contains(&id) {
            return Err(invalid_answers(format!(
                "问题 {} 选择了不存在的选项：{id}",
                question.id.trim()
            )));
        }
        if selected.iter().any(|existing| existing == id) {
            return Err(invalid_answers(format!(
                "问题 {} 的选项被重复选择：{id}",
                question.id.trim()
            )));
        }
        selected.push(id.to_owned());
    }
    Ok(selected)
}

fn normalize_custom_answer(raw: Option<&str>) -> Result<Option<String>, QuestionError> {
    let Some(value) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if value.chars().count() > MAX_CUSTOM_ANSWER_CHARS {
        return Err(invalid_answers(format!(
            "自定义答案不能超过 {MAX_CUSTOM_ANSWER_CHARS} 个字符"
        )));
    }
    Ok(Some(value.to_owned()))
}

fn normalize_supplement(raw: Option<&str>) -> Result<Option<String>, QuestionError> {
    let Some(value) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if value.chars().count() > MAX_SUPPLEMENT_CHARS {
        return Err(invalid_answers(format!(
            "补充回答不能超过 {MAX_SUPPLEMENT_CHARS} 个字符"
        )));
    }
    Ok(Some(value.to_owned()))
}

fn invalid_questions(reason: impl Into<String>) -> QuestionError {
    QuestionError::InvalidQuestions(reason.into())
}

fn invalid_answers(reason: impl Into<String>) -> QuestionError {
    QuestionError::InvalidAnswers(reason.into())
}
