//! `load_skill` 工具：按名称加载 Skill 正文（渐进式披露第二层）。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::support::{check_cancelled, parse_arguments};
use crate::harness::skills::SkillCatalog;

const SKILL_BODY_HEADER: &str = "技能指令（来自 SKILL.md）：\n";
const SKILL_DIR_HINT: &str = "\n\n技能目录（需要附属脚本或资料时用 read_file/grep 读取）：";
const SKILL_ALLOWED_TOOLS_HINT: &str = "\n\n推荐工具白名单（frontmatter allowed-tools）：";
const SKILL_RESOURCES_HEADER: &str = "\n\n技能附带资源（相对技能目录，可用 read_file 读取）：";
const SKILL_ARGS_HEADER: &str = "\n\n调用参数（用户/任务提供，仅作为技能执行上下文）：\n";
const MAX_SKILL_ARGS_CHARS: usize = 2_000;
const SKILL_MODEL_DISABLED: &str =
    "该技能禁止模型调用（disable-model-invocation=true），只能由用户显式触发";

#[derive(Debug, Clone, Deserialize)]
struct LoadSkillArgs {
    name: String,
    #[serde(default)]
    args: Option<String>,
}

/// Skill 按需加载工具。
pub struct LoadSkillTool {
    catalog: Arc<dyn SkillCatalog>,
}

impl LoadSkillTool {
    /// 使用技能目录端口创建工具。
    pub fn new(catalog: Arc<dyn SkillCatalog>) -> Self {
        Self { catalog }
    }
}

impl Tool for LoadSkillTool {
    fn name(&self) -> &str {
        tool_names::LOAD_SKILL
    }

    fn description(&self) -> &str {
        "按名称加载可用技能的完整指令；技能正文不会预先注入，需要时再调用。可选 args 传入本次任务的补充参数或上下文。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": {"type": "string", "description": "技能索引中列出的技能名"},
                "args": {
                    "type": "string",
                    "maxLength": MAX_SKILL_ARGS_CHARS,
                    "description": "可选：传给本次技能调用的参数或补充说明"
                }
            },
            "required": ["name"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: LoadSkillArgs = parse_arguments(arguments)?;
            let name = args.name.trim().to_owned();
            if name.is_empty() {
                return Err(ToolError::InvalidArguments("技能名不能为空".to_owned()));
            }
            let skill_args = args
                .args
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            if let Some(value) = &skill_args
                && value.chars().count() > MAX_SKILL_ARGS_CHARS
            {
                return Err(ToolError::InvalidArguments(format!(
                    "args 不能超过 {MAX_SKILL_ARGS_CHARS} 个字符"
                )));
            }
            let catalog = Arc::clone(&self.catalog);
            let project_dir = context.cwd.clone();
            let loaded = tokio::task::spawn_blocking(move || {
                let document = catalog.load(&name, &project_dir)?;
                let resources = catalog.resources(&name, &project_dir)?;
                Ok::<_, crate::harness::skills::SkillError>((document, resources))
            })
            .await
            .map_err(|error| ToolError::Io(error.to_string()))?;
            match loaded {
                Ok((document, resources)) => {
                    if document.metadata.disable_model_invocation {
                        return Ok(ToolOutput::error(SKILL_MODEL_DISABLED));
                    }
                    let mut output = format!(
                        "{SKILL_BODY_HEADER}{}{SKILL_DIR_HINT}{}",
                        document.body,
                        document.metadata.dir.display()
                    );
                    if !document.metadata.allowed_tools.is_empty() {
                        output.push_str(SKILL_ALLOWED_TOOLS_HINT);
                        output.push_str(&document.metadata.allowed_tools.join(" "));
                    }
                    if let Some(model) = &document.metadata.model {
                        output.push_str("\n\n技能模型覆盖：");
                        output.push_str(model);
                    }
                    if !document.metadata.metadata.is_empty() {
                        output.push_str("\n\n技能元数据：");
                        for (key, value) in &document.metadata.metadata {
                            output.push_str(&format!("\n- {key}: {value}"));
                        }
                    }
                    if let Some(skill_args) = &skill_args {
                        output.push_str(SKILL_ARGS_HEADER);
                        output.push_str(skill_args);
                    }
                    append_resources(&mut output, &resources);
                    Ok(ToolOutput::success(output))
                }
                Err(error) => Ok(ToolOutput::error(format!("加载技能失败：{error}"))),
            }
        })
    }
}

fn append_resources(output: &mut String, resources: &crate::harness::skills::SkillResources) {
    if resources.references.is_empty() && resources.scripts.is_empty() {
        return;
    }
    output.push_str(SKILL_RESOURCES_HEADER);
    for reference in &resources.references {
        output.push_str("\n- ");
        output.push_str(reference);
    }
    for script in &resources.scripts {
        output.push_str("\n- ");
        output.push_str(script);
    }
}
