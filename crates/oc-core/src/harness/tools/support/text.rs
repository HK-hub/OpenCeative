//! 工具输出文本截断辅助。

/// 输出被截断时追加的提示后缀。
pub(crate) const TRUNCATED_SUFFIX: &str = "\n...[输出已截断]";

pub(crate) fn truncate_output(content: String, max_chars: usize) -> String {
    if content.chars().count() <= max_chars {
        return content;
    }
    let mut truncated: String = content.chars().take(max_chars).collect();
    truncated.push_str(TRUNCATED_SUFFIX);
    truncated
}
