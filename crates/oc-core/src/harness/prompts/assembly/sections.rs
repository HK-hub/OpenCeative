//! section 渲染与内容指纹：每个 section 独立渲染，便于按需重算与诊断。

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use crate::harness::context::ProjectInstructions;
use crate::harness::provider::ToolDefinition;
use crate::harness::skills::{SkillMetadata, render_skill_index};

use super::super::registry::{DEFAULT_PROMPT_TEMPLATE, builtin_registry};
use super::super::render::{IDENTITY_HEADER, render_template};
use super::super::template::PromptVariables;
use super::types::PromptAssemblyInput;

/// 已知 section 名称（配置模板校验与装配共用）。
pub const SECTION_NAMES: [&str; 8] = [
    "identity",
    "style",
    "tools",
    "skills",
    "workspace",
    "platform",
    "project_instructions",
    "user_identity",
];

const MAX_TOOL_DESCRIPTION_CHARS: usize = 160;
const MAX_TOOLS_IN_PROMPT: usize = 64;
const DEFERRED_TOOLS_HINT_PREFIX: &str = "\n- 另有 ";
const DEFERRED_TOOLS_HINT_MIDDLE: &str = " 个延迟工具未列出；可使用 ";
const DEFERRED_TOOLS_HINT_SUFFIX: &str = " 按关键词或 select:<name> 查找并激活。\n";

/// 判断占位符名称是否为已知 section。
pub fn is_known_section(name: &str) -> bool {
    SECTION_NAMES.contains(&name)
}

/// 计算指定 section 的内容指纹；输入不变时缓存命中。
pub(super) fn fingerprint(name: &str, input: &PromptAssemblyInput) -> u64 {
    match name {
        "identity" => hash_parts(&[&input.identity]),
        "style" => hash_parts(&[
            &input.style_template,
            &input.workspace,
            &input.platform,
            &input.date,
        ]),
        "tools" => hash_tools(&input.tools, input.deferred_tool_count),
        "skills" => hash_skills(&input.skills, input.omitted_skills),
        "workspace" => hash_parts(&[
            &input.workspace,
            &input.additional_dirs.join("\n"),
            input.git_branch.as_deref().unwrap_or(""),
            &input
                .git_dirty
                .map_or_else(|| "unknown".to_owned(), |dirty| dirty.to_string()),
        ]),
        "platform" => hash_parts(&[&input.platform, &input.shell, &input.date]),
        "project_instructions" => hash_parts(&[&input
            .project_instructions
            .as_ref()
            .map(ProjectInstructions::render)
            .unwrap_or_default()]),
        "user_identity" => hash_parts(&[&input.user_identity]),
        _ => 0,
    }
}

/// 渲染指定 section；空内容返回 `None`，装配时折叠为空串。
pub(super) fn render(name: &str, input: &PromptAssemblyInput) -> Option<String> {
    match name {
        "identity" => Some(input.identity.trim())
            .filter(|value| !value.is_empty())
            .map(str::to_owned),
        "style" => render_style_section(input),
        "tools" => render_tools_section(&input.tools, input.deferred_tool_count),
        "skills" => (!input.skills.is_empty())
            .then(|| render_skill_index(&input.skills, input.omitted_skills)),
        "workspace" => render_workspace_section(input),
        "platform" => render_platform_section(input),
        "project_instructions" => {
            let rendered = input
                .project_instructions
                .as_ref()
                .map(ProjectInstructions::render)
                .unwrap_or_default();
            (!rendered.trim().is_empty()).then_some(rendered)
        }
        "user_identity" => {
            let trimmed = input.user_identity.trim();
            (!trimmed.is_empty()).then(|| format!("{IDENTITY_HEADER}{trimmed}"))
        }
        _ => None,
    }
}

fn render_style_section(input: &PromptAssemblyInput) -> Option<String> {
    let registry = builtin_registry();
    let template = registry
        .get(&input.style_template)
        .or_else(|| registry.get(DEFAULT_PROMPT_TEMPLATE))?;
    let variables = PromptVariables {
        workspace: input.workspace.clone(),
        platform: input.platform.clone(),
        identity: String::new(),
        date: input.date.clone(),
    };
    let rendered = render_template(template, &variables);
    (!rendered.trim().is_empty()).then_some(rendered)
}

fn render_tools_section(tools: &[ToolDefinition], deferred_tool_count: usize) -> Option<String> {
    if tools.is_empty() {
        return None;
    }
    let mut sorted: Vec<&ToolDefinition> = tools.iter().collect();
    sorted.sort_by(|left, right| left.name.cmp(&right.name));
    let total = sorted.len();
    let mut rendered = String::from(
        "# 可用工具\n仅调用下列工具；参数必须符合各自 JSON Schema。独立只读工具可并行调用；变更类与命令类工具受策略与审批约束。\n",
    );
    for tool in sorted.into_iter().take(MAX_TOOLS_IN_PROMPT) {
        let description = normalize_inline(&tool.description, MAX_TOOL_DESCRIPTION_CHARS);
        rendered.push_str("- `");
        rendered.push_str(&tool.name);
        rendered.push('`');
        if !description.is_empty() {
            rendered.push('：');
            rendered.push_str(&description);
        }
        rendered.push('\n');
    }
    if total > MAX_TOOLS_IN_PROMPT {
        rendered.push_str(&format!(
            "- …另有 {} 个工具未在提示词中列出（仍可通过工具定义调用）\n",
            total - MAX_TOOLS_IN_PROMPT
        ));
    }
    let has_tool_search = tools
        .iter()
        .any(|tool| tool.name == oc_protocol::tools::TOOL_SEARCH);
    if deferred_tool_count > 0 && has_tool_search {
        rendered.push_str(DEFERRED_TOOLS_HINT_PREFIX);
        rendered.push_str(&deferred_tool_count.to_string());
        rendered.push_str(DEFERRED_TOOLS_HINT_MIDDLE);
        rendered.push_str(oc_protocol::tools::TOOL_SEARCH);
        rendered.push_str(DEFERRED_TOOLS_HINT_SUFFIX);
    }
    Some(rendered)
}

fn render_workspace_section(input: &PromptAssemblyInput) -> Option<String> {
    if input.workspace.trim().is_empty() {
        return None;
    }
    let branch = input.git_branch.as_deref().map_or_else(
        || "未检测到 Git 仓库".to_owned(),
        |branch| format!("Git 分支/提交：{branch}"),
    );
    let dirty = match input.git_dirty {
        Some(true) => "存在未提交变更",
        Some(false) => "干净",
        None => "未探测",
    };
    let mut rendered = format!("# 工作区\n- 工作目录：{}\n", input.workspace);
    if !input.additional_dirs.is_empty() {
        rendered.push_str("- 附加授权目录（仅绝对路径可访问）：\n");
        for dir in &input.additional_dirs {
            rendered.push_str("- ");
            rendered.push_str(dir);
            rendered.push('\n');
        }
    }
    rendered.push_str(&format!("- {branch}\n- Git 状态：{dirty}\n"));
    Some(rendered)
}

fn render_platform_section(input: &PromptAssemblyInput) -> Option<String> {
    Some(format!(
        "# 当前运行环境\n- 操作系统：{}\n- 终端 shell：{}\n- 当前 UTC 日期：{}\n",
        input.platform, input.shell, input.date
    ))
}

fn normalize_inline(text: &str, limit: usize) -> String {
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= limit {
        return collapsed;
    }
    let mut truncated: String = collapsed.chars().take(limit).collect();
    truncated.push('…');
    truncated
}

fn hash_parts(parts: &[&str]) -> u64 {
    let mut hasher = DefaultHasher::new();
    for part in parts {
        part.hash(&mut hasher);
    }
    hasher.finish()
}

fn hash_tools(tools: &[ToolDefinition], deferred_tool_count: usize) -> u64 {
    let mut hasher = DefaultHasher::new();
    deferred_tool_count.hash(&mut hasher);
    for tool in tools {
        tool.name.hash(&mut hasher);
        tool.description.hash(&mut hasher);
        tool.parameters.to_string().hash(&mut hasher);
    }
    hasher.finish()
}

fn hash_skills(skills: &[SkillMetadata], omitted: usize) -> u64 {
    let mut hasher = DefaultHasher::new();
    omitted.hash(&mut hasher);
    for skill in skills {
        skill.name.hash(&mut hasher);
        skill.description.hash(&mut hasher);
        skill.scope.as_str().hash(&mut hasher);
    }
    hasher.finish()
}
