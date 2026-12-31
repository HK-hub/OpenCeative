//! 提示词输入块渲染辅助。

/// 转义 XML 风格边界标签的属性值。
pub(crate) fn escape_attribute(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '"' => escaped.push_str("&quot;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '\n' | '\r' | '\t' => escaped.push(' '),
            other => escaped.push(other),
        }
    }
    escaped
}

/// 按 `skill 块 → 用户文本 → file 块` 组装最终提示词。
pub(crate) fn compose(skill_blocks: &[String], text: &str, file_blocks: &[String]) -> String {
    let mut sections: Vec<&str> = Vec::with_capacity(skill_blocks.len() + file_blocks.len() + 1);
    sections.extend(skill_blocks.iter().map(String::as_str));
    if !text.trim().is_empty() {
        sections.push(text);
    }
    sections.extend(file_blocks.iter().map(String::as_str));
    sections.join("\n\n")
}
