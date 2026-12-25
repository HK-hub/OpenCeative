//! HTML 转 Markdown：复用 `htmd`，并在转换前阻止恶意深层嵌套造成超线性耗时。

use super::types::WebFetchError;

const MAX_HTML_NESTING_DEPTH: usize = 512;
const VOID_ELEMENTS: [&str; 14] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

pub(super) fn html_to_markdown(html: &str) -> Result<String, WebFetchError> {
    if exceeds_nesting_depth(html) {
        // 超深嵌套页面直接返回原文，避免在事件循环内触发超线性 DOM 遍历。
        return Ok(html.to_owned());
    }
    htmd::convert(html).map_err(|error| WebFetchError::Conversion(error.to_string()))
}

fn exceeds_nesting_depth(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut index = 0;
    let mut depth = 0usize;
    while index < bytes.len() {
        if bytes[index] != b'<' {
            index += 1;
            continue;
        }
        if lower[index..].starts_with("<!--") {
            index = skip_comment(&lower, index);
            continue;
        }
        let closing = lower[index..].starts_with("</");
        let name_start = index + if closing { 2 } else { 1 };
        let name_end = scan_tag_name(bytes, name_start);
        if name_end == name_start {
            index += 1;
            continue;
        }
        let name = &lower[name_start..name_end];
        let Some(tag_end) = find_tag_end(bytes, name_end) else {
            break;
        };
        let self_closing = tag_end > name_end && bytes[tag_end - 1] == b'/';
        index = tag_end + 1;
        if matches!(name, "script" | "style") && !closing {
            index = skip_raw_text(&lower, index, name);
            continue;
        }
        if closing {
            depth = depth.saturating_sub(1);
        } else if !self_closing && !VOID_ELEMENTS.contains(&name) {
            depth += 1;
            if depth > MAX_HTML_NESTING_DEPTH {
                return true;
            }
        }
    }
    false
}

fn skip_comment(lower: &str, start: usize) -> usize {
    lower[start + 4..]
        .find("-->")
        .map_or(lower.len(), |offset| start + 4 + offset + 3)
}

fn scan_tag_name(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len()
        && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'-' || bytes[index] == b':')
    {
        index += 1;
    }
    index
}

fn find_tag_end(bytes: &[u8], mut index: usize) -> Option<usize> {
    let mut quote = None;
    while index < bytes.len() {
        match bytes[index] {
            b'"' | b'\'' if quote.is_none() => quote = Some(bytes[index]),
            byte if Some(byte) == quote => quote = None,
            b'>' if quote.is_none() => return Some(index),
            _ => {}
        }
        index += 1;
    }
    None
}

fn skip_raw_text(lower: &str, start: usize, name: &str) -> usize {
    let marker = format!("</{name}");
    lower[start..]
        .find(&marker)
        .map_or(lower.len(), |offset| start + offset)
}
