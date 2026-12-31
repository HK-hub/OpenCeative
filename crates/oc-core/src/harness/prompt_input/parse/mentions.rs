//! `@file` 与 `$skill` 文本提及扫描。
//!
//! 扫描跳过围栏代码块与行内代码；`@` 与 `$` 前有转义或标识符延续时不匹配。
//! 单遍线性扫描，路径/技能名提取均处理 UTF-8 字节边界。

use std::collections::BTreeSet;

use super::super::constants::{
    FILE_MENTION_PREFIX, SKILL_MENTION_PREFIX, is_file_boundary_byte, is_skill_boundary_byte,
};
use super::types::{FileMention, LineRange};

/// 扫描结果。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Mentions {
    pub(crate) skills: Vec<String>,
    pub(crate) files: Vec<FileMention>,
}

/// 扫描文本中的 `$skill` 与 `@file` 提及（保序去重）。
pub(crate) fn scan_mentions(text: &str) -> Mentions {
    let mask = code_mask(text);
    let bytes = text.as_bytes();
    let mut skills = Vec::new();
    let mut skill_seen = BTreeSet::new();
    let mut files = Vec::new();
    let mut file_seen = BTreeSet::new();
    let mut index = 0;
    while index < bytes.len() {
        if mask.get(index).copied().unwrap_or(false) {
            index += char_len_at(text, index);
            continue;
        }
        let byte = bytes[index];
        let previous = bytes[..index].last().copied();
        if byte == FILE_MENTION_PREFIX as u8
            && previous.is_none_or(is_file_boundary_byte)
            && let Some((mention, end)) = parse_file_mention(text, index)
        {
            if file_seen.insert(file_key(&mention)) {
                files.push(mention);
            }
            index = end;
            continue;
        }
        if byte == SKILL_MENTION_PREFIX as u8
            && previous.is_none_or(is_skill_boundary_byte)
            && let Some((name, end)) = parse_skill_mention(text, index)
        {
            if skill_seen.insert(name.clone()) {
                skills.push(name);
            }
            index = end;
            continue;
        }
        index += char_len_at(text, index);
    }
    Mentions { skills, files }
}

fn file_key(mention: &FileMention) -> String {
    let (start, end) = mention.line_range.map_or((0, 0), |range| {
        (range.start, range.end.unwrap_or(range.start))
    });
    format!("{}\0{start}\0{end}", mention.path)
}

fn parse_file_mention(text: &str, at: usize) -> Option<(FileMention, usize)> {
    let start = at + 1;
    let bytes = text.as_bytes();
    if bytes.get(start) == Some(&b'"') {
        return parse_quoted_file_mention(text, start + 1);
    }
    let end = text[start..]
        .char_indices()
        .find(|(_, ch)| ch.is_whitespace())
        .map_or(text.len(), |(offset, _)| start + offset);
    let token = text[start..end].trim_end_matches([
        '.', ',', ';', ':', '!', '?', '，', '。', '；', '：', '！', '？', '、',
    ]);
    let (path, line_range) = split_line_range(token)?;
    if path.is_empty() || path.chars().any(char::is_control) {
        return None;
    }
    Some((
        FileMention {
            path: path.to_owned(),
            line_range,
        },
        end,
    ))
}

fn parse_quoted_file_mention(text: &str, inner_start: usize) -> Option<(FileMention, usize)> {
    let bytes = text.as_bytes();
    let close = bytes[inner_start..]
        .iter()
        .position(|byte| *byte == b'"')
        .map(|offset| inner_start + offset)?;
    let path = &text[inner_start..close];
    if path.is_empty() || path.chars().any(char::is_control) {
        return None;
    }
    let after = close + 1;
    let (line_range, end) = match parse_line_range(&text[after..]) {
        Some((range, consumed)) => (Some(range), after + consumed),
        None => (None, after),
    };
    Some((
        FileMention {
            path: path.to_owned(),
            line_range,
        },
        end,
    ))
}

fn split_line_range(token: &str) -> Option<(&str, Option<LineRange>)> {
    if let Some(hash) = token.rfind("#L")
        && let Some((range, consumed)) = parse_line_range(&token[hash..])
        && consumed == token.len() - hash
    {
        return Some((token[..hash].trim_end_matches([' ', '\t']), Some(range)));
    }
    (!token.is_empty()).then_some((token, None))
}

fn parse_line_range(text: &str) -> Option<(LineRange, usize)> {
    let rest = text.strip_prefix("#L")?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let start = rest[..digits].parse::<u64>().ok()?;
    if start == 0 {
        return None;
    }
    let mut consumed = 2 + digits;
    let mut end = None;
    if let Some(after_dash) = rest[digits..].strip_prefix('-') {
        let without_l = after_dash.strip_prefix('L');
        let prefix_len = usize::from(without_l.is_some());
        let body = without_l.unwrap_or(after_dash);
        let end_digits = body.bytes().take_while(u8::is_ascii_digit).count();
        if end_digits == 0 {
            return None;
        }
        let value = body[..end_digits].parse::<u64>().ok()?;
        if value < start {
            return None;
        }
        consumed += 1 + prefix_len + end_digits;
        end = Some(value);
    }
    Some((LineRange { start, end }, consumed))
}

fn parse_skill_mention(text: &str, dollar: usize) -> Option<(String, usize)> {
    let start = dollar + 1;
    let bytes = text.as_bytes();
    let first = *bytes.get(start)?;
    if !first.is_ascii_lowercase() {
        return None;
    }
    let mut end = start + 1;
    while let Some(byte) = bytes.get(end)
        && (byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-'))
    {
        end += 1;
    }
    Some((text[start..end].to_owned(), end))
}

fn char_len_at(text: &str, index: usize) -> usize {
    text[index..].chars().next().map_or(1, char::len_utf8)
}

fn code_mask(text: &str) -> Vec<bool> {
    let mut mask = vec![false; text.len()];
    let mut offset = 0;
    let mut fence: Option<(u8, usize)> = None;
    for line in text.split_inclusive('\n') {
        let base = offset;
        offset += line.len();
        let trimmed = line.trim_start();
        if let Some((marker, length)) = fence {
            mark(&mut mask, base, offset);
            if let Some((ending, count)) = fence_prefix(trimmed)
                && ending == marker
                && count >= length
                && trimmed[count..].trim().is_empty()
            {
                fence = None;
            }
            continue;
        }
        if let Some((marker, length)) = fence_prefix(trimmed) {
            fence = Some((marker, length));
            mark(&mut mask, base, offset);
            continue;
        }
        mark_inline_code(line, base, &mut mask);
    }
    mask
}

fn fence_prefix(trimmed: &str) -> Option<(u8, usize)> {
    let marker = *trimmed.as_bytes().first()?;
    if !matches!(marker, b'`' | b'~') {
        return None;
    }
    let count = trimmed.bytes().take_while(|byte| *byte == marker).count();
    (count >= 3).then_some((marker, count))
}

fn mark_inline_code(line: &str, base: usize, mask: &mut [bool]) {
    let bytes = line.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'`' {
            index += 1;
            continue;
        }
        let run = bytes[index..]
            .iter()
            .take_while(|byte| **byte == b'`')
            .count();
        let mut cursor = index + run;
        let mut closing = None;
        while cursor < bytes.len() {
            if bytes[cursor] == b'`' {
                let count = bytes[cursor..]
                    .iter()
                    .take_while(|byte| **byte == b'`')
                    .count();
                if count == run {
                    closing = Some(cursor + run);
                    break;
                }
                cursor += count;
            } else {
                cursor += 1;
            }
        }
        if let Some(end) = closing {
            mark(mask, base + index, base + end);
            index = end;
        } else {
            index += run;
        }
    }
}

fn mark(mask: &mut [bool], start: usize, end: usize) {
    for value in &mut mask[start..end] {
        *value = true;
    }
}
