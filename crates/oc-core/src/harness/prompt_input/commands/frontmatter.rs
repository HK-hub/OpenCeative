//! Markdown 命令文件的 frontmatter 与正文拆分。

const FRONTMATTER_MARKER: &str = "---";
const FRONTMATTER_END_ALT: &str = "...";

/// 拆分命令文件，返回 `(description, template_body)`。
pub(crate) fn parse_command_file(content: &str) -> (Option<String>, String) {
    let trimmed = content.strip_prefix('\u{feff}').unwrap_or(content);
    let Some((yaml, body)) = split_frontmatter(trimmed) else {
        return (None, trimmed.trim().to_owned());
    };
    let description = serde_yml::from_str::<serde_yml::Value>(yaml)
        .ok()
        .and_then(|value| match value {
            serde_yml::Value::Mapping(mapping) => mapping
                .get(serde_yml::Value::String("description".to_owned()))
                .and_then(|value| value.as_str())
                .map(|text| text.trim().to_owned())
                .filter(|text| !text.is_empty()),
            _ => None,
        });
    (description, body.trim().to_owned())
}

fn split_frontmatter(content: &str) -> Option<(&str, &str)> {
    let first_line_end = content.find('\n')?;
    if content[..first_line_end].trim() != FRONTMATTER_MARKER {
        return None;
    }
    let rest = &content[first_line_end + 1..];
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        let marker = line.trim_end_matches(['\r', '\n']).trim();
        if marker == FRONTMATTER_MARKER || marker == FRONTMATTER_END_ALT {
            return Some((&rest[..offset], &rest[offset + line.len()..]));
        }
        offset += line.len();
    }
    None
}
