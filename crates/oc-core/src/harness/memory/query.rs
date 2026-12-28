//! 检索词切分与作用域解析。
//!
//! 这里不做语言学分词：只把查询切成「字母/数字连续段」与「CJK 连续段」，
//! 用于 SQL 子串候选过滤；语义检索留给 `MemoryRetriever` 的后续实现。

use super::types::MemoryScope;

/// 单次检索允许的最大检索词数量。
pub const MAX_QUERY_TERMS: usize = 8;
/// 拉丁文检索词的最短长度。
pub const MIN_LATIN_TERM_CHARS: usize = 2;
/// 用户级作用域固定标识。
pub const USER_SCOPE_ID: &str = "user";

/// 判断字符是否属于 CJK 统一表意文字区段。
pub fn is_cjk(character: char) -> bool {
    matches!(character as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF)
}

/// 把查询文本切成检索词（小写、去重、保序、有界）。
pub fn query_terms(query: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut current_is_cjk = false;
    for character in query.chars() {
        let cjk = is_cjk(character);
        let keep = character.is_alphanumeric() || cjk;
        if keep && (current.is_empty() || cjk == current_is_cjk) {
            current.push(character);
            current_is_cjk = cjk;
            continue;
        }
        push_term(&mut terms, &current, current_is_cjk);
        current.clear();
        if keep {
            current.push(character);
            current_is_cjk = cjk;
        }
    }
    push_term(&mut terms, &current, current_is_cjk);
    terms.truncate(MAX_QUERY_TERMS);
    terms
}

fn push_term(terms: &mut Vec<String>, raw: &str, is_cjk_term: bool) {
    if raw.is_empty() {
        return;
    }
    if !is_cjk_term && raw.chars().count() < MIN_LATIN_TERM_CHARS {
        return;
    }
    let term = raw.to_lowercase();
    if !terms.contains(&term) {
        terms.push(term);
    }
}

/// 构造召回可见的作用域组合：用户级 + 项目级 + 当前会话级。
pub fn recall_scopes(project_id: &str, session_id: &str) -> Vec<(MemoryScope, String)> {
    vec![
        (MemoryScope::User, USER_SCOPE_ID.to_owned()),
        (MemoryScope::Project, project_id.to_owned()),
        (MemoryScope::Session, session_id.to_owned()),
    ]
}
