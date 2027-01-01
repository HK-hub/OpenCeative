//! 模糊匹配与排序：用于命令、文件与技能补全。
//!
//! 评分越低越好（与 fzf 习惯一致）：连续匹配奖励、间隙惩罚、词边界奖励。

/// 匹配结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FuzzyMatch {
    /// 是否匹配。
    pub matches: bool,
    /// 分数（越小越好）。
    pub score: i32,
}

/// 连续匹配奖励权重。
const CONSECUTIVE_BONUS: i32 = 5;
/// 间隙惩罚权重。
const GAP_PENALTY: i32 = 2;
/// 词边界奖励权重。
const WORD_BOUNDARY_BONUS: i32 = 6;
/// 完全相等奖励。
const EXACT_BONUS: i32 = 20;
/// 前缀奖励。
const PREFIX_BONUS: i32 = 12;
/// 长度惩罚上限（避免过长文本挤占排序）。
const MAX_LENGTH_PENALTY: i32 = 12;

/// 判断 `query` 的字符是否按序出现在 `text` 中并给出分数。
pub fn fuzzy_match(query: &str, text: &str) -> FuzzyMatch {
    if query.is_empty() {
        return FuzzyMatch {
            matches: true,
            score: 0,
        };
    }
    let query_lower: Vec<char> = query.to_lowercase().chars().collect();
    let text_lower: Vec<char> = text.to_lowercase().chars().collect();
    if query_lower.len() > text_lower.len() {
        return FuzzyMatch {
            matches: false,
            score: 0,
        };
    }
    let mut query_index = 0;
    let mut score = 0;
    let mut last_match: Option<usize> = None;
    let mut consecutive = 0;
    for (position, character) in text_lower.iter().enumerate() {
        if query_index >= query_lower.len() {
            break;
        }
        if *character != query_lower[query_index] {
            continue;
        }
        if last_match == Some(position.wrapping_sub(1)) && position > 0 {
            consecutive += 1;
            score -= consecutive * CONSECUTIVE_BONUS;
        } else {
            consecutive = 0;
            if let Some(previous) = last_match {
                score += (position - previous - 1) as i32 * GAP_PENALTY;
            }
        }
        if is_word_boundary(&text_lower, position) {
            score -= WORD_BOUNDARY_BONUS;
        }
        last_match = Some(position);
        query_index += 1;
    }
    if query_index < query_lower.len() {
        return FuzzyMatch {
            matches: false,
            score: 0,
        };
    }
    if text_lower == query_lower {
        score -= EXACT_BONUS;
    } else if text_lower.starts_with(&query_lower) {
        score -= PREFIX_BONUS;
    }
    score += (text_lower.len() as i32).min(MAX_LENGTH_PENALTY);
    FuzzyMatch {
        matches: true,
        score,
    }
}

fn is_word_boundary(text: &[char], position: usize) -> bool {
    if position == 0 {
        return true;
    }
    matches!(
        text[position - 1],
        ' ' | '\t' | '-' | '_' | '.' | '/' | ':' | '\\' | '@' | '$'
    )
}

/// 过滤并按分数升序排序（稳定：同分保持原顺序）。
pub fn fuzzy_filter<'a, T, F>(query: &str, items: &'a [T], key: F) -> Vec<&'a T>
where
    F: Fn(&T) -> String,
{
    let mut scored: Vec<(usize, i32, &T)> = items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let result = fuzzy_match(query, &key(item));
            result.matches.then_some((index, result.score, item))
        })
        .collect();
    scored.sort_by(|left, right| left.1.cmp(&right.1).then(left.0.cmp(&right.0)));
    scored.into_iter().map(|(_, _, item)| item).collect()
}
