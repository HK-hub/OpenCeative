//! 模板渲染：占位符替换与最终系统提示词拼装。

use super::template::{PromptTemplate, PromptVariables};

const VAR_WORKSPACE: &str = "{{workspace}}";
const VAR_PLATFORM: &str = "{{platform}}";
const VAR_IDENTITY: &str = "{{identity}}";
const VAR_DATE: &str = "{{date}}";

/// 身份区块标题：与 Codex 的 `{{ personality }}` 插槽同义，便于用户替换。
pub const IDENTITY_HEADER: &str = "# 用户身份与偏好\n";

/// 渲染单个模板：替换变量占位符并保持正文顺序不变。
pub fn render_template(template: &PromptTemplate, variables: &PromptVariables) -> String {
    template
        .body
        .replace(VAR_WORKSPACE, &variables.workspace)
        .replace(VAR_PLATFORM, &variables.platform)
        .replace(VAR_DATE, &variables.date)
        .replace(VAR_IDENTITY, &identity_block(&variables.identity))
}

/// 组合最终系统提示词：模板正文在前，身份区块在后（稳定前缀利于 Prompt Cache）。
pub fn compose(template: &PromptTemplate, variables: &PromptVariables) -> String {
    let rendered = render_template(template, variables);
    if rendered.contains(VAR_IDENTITY) {
        return rendered;
    }
    let identity = identity_block(&variables.identity);
    if identity.is_empty() {
        return rendered;
    }
    format!("{rendered}\n\n{identity}")
}

fn identity_block(identity: &str) -> String {
    let trimmed = identity.trim();
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("{IDENTITY_HEADER}{trimmed}")
    }
}
