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

#[derive(Debug, Clone, Deserialize)]
struct LoadSkillArgs {
    name: String,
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
        "按名称加载可用技能的完整指令；技能正文不会预先注入，需要时再调用。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {"name": {"type": "string", "description": "技能索引中列出的技能名"}},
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
                    let mut output = format!(
                        "{SKILL_BODY_HEADER}{}{SKILL_DIR_HINT}{}",
                        document.body,
                        document.metadata.dir.display()
                    );
                    if !document.metadata.allowed_tools.is_empty() {
                        output.push_str(SKILL_ALLOWED_TOOLS_HINT);
                        output.push_str(&document.metadata.allowed_tools.join(" "));
                    }
                    if !document.metadata.metadata.is_empty() {
                        output.push_str("\n\n技能元数据：");
                        for (key, value) in &document.metadata.metadata {
                            output.push_str(&format!("\n- {key}: {value}"));
                        }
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
