//! 显式 `$skill` 材料化：加载正文、生成 `<skill>` 块并返回激活作用域。

use std::collections::BTreeSet;
use std::path::Path;

use crate::harness::skills::{SkillCatalog, SkillError};

use super::super::error::PromptInputError;
use super::super::settings::PromptInputSettings;
use super::super::types::PromptSkillActivation;
use super::render::escape_attribute;

/// 解析显式 Skill 提及。
///
/// 未知名称（`$HOME` 等）保持原文本，不视为错误；目录读取/加载异常则 fail closed。
pub(crate) fn resolve_skills(
    catalog: &dyn SkillCatalog,
    names: &[String],
    cwd: &Path,
    settings: PromptInputSettings,
) -> Result<(Vec<String>, Vec<PromptSkillActivation>), PromptInputError> {
    let unique = unique_names(names);
    if unique.len() > settings.max_skill_mentions {
        return Err(PromptInputError::TooManySkills(settings.max_skill_mentions));
    }
    let mut blocks = Vec::new();
    let mut activations = Vec::new();
    for name in &unique {
        match catalog.load(name, cwd) {
            Ok(document) => {
                let chars = document.body.chars().count();
                if chars > settings.max_skill_chars {
                    return Err(PromptInputError::SkillTooLarge {
                        name: name.clone(),
                        chars,
                        max: settings.max_skill_chars,
                    });
                }
                let block = render_skill_block(&document);
                blocks.push(block);
                activations.push(PromptSkillActivation {
                    name: name.clone(),
                    allowed_tools: document.metadata.allowed_tools,
                    model: document.metadata.model,
                });
            }
            Err(SkillError::NotFound(_)) => continue,
            Err(error) => {
                return Err(PromptInputError::SkillLoad {
                    name: name.clone(),
                    reason: error.to_string(),
                });
            }
        }
    }
    Ok((blocks, activations))
}

fn render_skill_block(document: &crate::harness::skills::SkillDocument) -> String {
    let metadata = &document.metadata;
    format!(
        "<skill name=\"{}\" location=\"{}\">\nReferences are relative to {}.\n\n{}\n</skill>",
        escape_attribute(&metadata.name),
        escape_attribute(&metadata.entry_file.display().to_string()),
        metadata.dir.display(),
        document.body.trim()
    )
}

/// 在独立集合中统计唯一名称，保留首次出现顺序。
fn unique_names(names: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    names
        .iter()
        .filter(|name| seen.insert((*name).clone()))
        .cloned()
        .collect()
}
