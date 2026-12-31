//! 命令参数分词与模板占位符替换。

use super::super::constants::{
    ARGUMENTS_FALLBACK_HEADER, arguments_token, is_placeholder_boundary,
};

/// 按空白切分命令参数；单/双引号成组并去除引号；保留 `[Image N]` 整体。
pub(crate) fn split_arguments(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cursor = 0;
    while cursor < input.len() {
        cursor = skip_whitespace(input, cursor);
        if cursor >= input.len() {
            break;
        }
        if input[cursor..].starts_with("[Image ")
            && let Some((value, end)) = read_image_placeholder(input, cursor)
        {
            args.push(value);
            cursor = end;
            continue;
        }
        if matches!(input.as_bytes()[cursor], b'"' | b'\'') {
            let (value, end) = read_quoted(input, cursor);
            args.push(value);
            cursor = end;
            continue;
        }
        let (value, end) = read_plain(input, cursor);
        if !value.is_empty() {
            args.push(value);
        }
        cursor = end;
    }
    args
}

fn skip_whitespace(input: &str, mut cursor: usize) -> usize {
    while let Some(ch) = input[cursor..].chars().next() {
        if !ch.is_whitespace() {
            break;
        }
        cursor += ch.len_utf8();
    }
    cursor
}

fn read_image_placeholder(input: &str, start: usize) -> Option<(String, usize)> {
    let close = input[start..].find(']')? + start;
    Some((input[start..=close].to_owned(), close + 1))
}

fn read_quoted(input: &str, start: usize) -> (String, usize) {
    let quote = input.as_bytes()[start];
    let mut cursor = start + 1;
    let mut value = String::new();
    while cursor < input.len() {
        let Some(ch) = input[cursor..].chars().next() else {
            break;
        };
        cursor += ch.len_utf8();
        if ch.is_ascii() && ch as u8 == quote {
            break;
        }
        value.push(ch);
    }
    (value, cursor)
}

fn read_plain(input: &str, start: usize) -> (String, usize) {
    let mut cursor = start;
    let mut value = String::new();
    while cursor < input.len() {
        let Some(ch) = input[cursor..].chars().next() else {
            break;
        };
        if ch.is_whitespace() {
            break;
        }
        value.push(ch);
        cursor += ch.len_utf8();
    }
    (value, cursor)
}

/// 展开命令模板的 `$ARGUMENTS` 与 `$1..$9` 占位符。
///
/// 插入的参数不会被递归展开；无任何占位符且参数非空时在末尾追加
/// `ARGUMENTS: <args>`（Claude Code 语义）。最高位位置占位符吸收剩余参数
/// （OpenCode 语义）。
pub(crate) fn expand_command_template(template: &str, raw_args: &str) -> String {
    let positional = split_arguments(raw_args);
    let max_positional = max_positional_placeholder(template);
    let mut output = String::with_capacity(template.len() + raw_args.len());
    let mut used_placeholder = false;
    let mut index = 0;
    while index < template.len() {
        let Some(ch) = template[index..].chars().next() else {
            break;
        };
        if ch != '$' {
            output.push(ch);
            index += ch.len_utf8();
            continue;
        }
        let after = index + 1;
        if let Some(consumed) = match_arguments_placeholder(template, after) {
            output.push_str(raw_args);
            used_placeholder = true;
            index = consumed;
            continue;
        }
        if let Some(digit) = template[after..].chars().next()
            && let Some(number) = digit.to_digit(10)
            && (1..=9).contains(&number)
            && template[after..]
                .chars()
                .nth(1)
                .is_none_or(|next| is_placeholder_boundary(next as u8) || !next.is_ascii())
        {
            let number = number as usize;
            let value = positional_value(&positional, number, max_positional);
            output.push_str(&value);
            used_placeholder = true;
            index = after + digit.len_utf8();
            continue;
        }
        output.push(ch);
        index += ch.len_utf8();
    }
    if !used_placeholder && !raw_args.trim().is_empty() {
        output.push_str(ARGUMENTS_FALLBACK_HEADER);
        output.push_str(raw_args.trim());
    }
    output
}

fn match_arguments_placeholder(template: &str, start: usize) -> Option<usize> {
    let token = arguments_token();
    let rest = template.get(start..)?;
    if !rest.starts_with(token) {
        return None;
    }
    let end = start + token.len();
    let boundary = template.as_bytes()[end..].first().copied();
    if boundary.is_some_and(|byte| !is_placeholder_boundary(byte)) {
        return None;
    }
    Some(end)
}

fn max_positional_placeholder(template: &str) -> usize {
    let mut max = 0;
    let mut index = 0;
    while index < template.len() {
        let Some(ch) = template[index..].chars().next() else {
            break;
        };
        if ch == '$'
            && let Some(digit) = template[index + 1..].chars().next()
            && let Some(number) = digit.to_digit(10)
            && (1..=9).contains(&number)
            && template[index + 1 + digit.len_utf8()..]
                .chars()
                .next()
                .is_none_or(|next| is_placeholder_boundary(next as u8) || !next.is_ascii())
        {
            max = max.max(number as usize);
        }
        index += ch.len_utf8();
    }
    max
}

fn positional_value(positional: &[String], number: usize, max_positional: usize) -> String {
    if number == 0 || number > positional.len() {
        return String::new();
    }
    if number == max_positional && positional.len() > number {
        positional[number - 1..].join(" ")
    } else {
        positional[number - 1].clone()
    }
}
