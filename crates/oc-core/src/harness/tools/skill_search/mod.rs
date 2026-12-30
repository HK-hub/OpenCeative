//! `skill_search` 工具：搜索或列出模型可见技能的第一层元数据。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::harness::discovery::{SearchDocument, TextRanker};
use crate::harness::skills::{MAX_SKILL_SEARCH_LIMIT, SkillCatalog, SkillMetadata};

use super::contract::{Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::support::{check_cancelled, parse_arguments};

mod constants;

use constants::{
    CATALOG_UNAVAILABLE, DISABLED, MAX_QUERY_CHARS, MAX_SUMMARY_CHARS, NO_MATCH_PREFIX, NO_SKILLS,
    RESULT_HEADER_MIDDLE, RESULT_HEADER_PREFIX, RESULT_HEADER_SUFFIX, TRUNCATED_SUFFIX,
    TRUNCATED_TAIL, UNTRUSTED_NOTICE,
};

const TOOL_DESCRIPTION: &str = "搜索或列出模型可见技能的名称与描述（不返回正文），用于在技能索引被预算截断或需要按任务查找技能时发现技能；确定技能名后调用 load_skill 加载完整指令。省略 query 时按名称列出全部可见技能。";

#[derive(Debug, Deserialize)]
struct SkillSearchArgs {
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

/// 技能搜索工具。
pub struct SkillSearchTool {
    catalog: Arc<dyn SkillCatalog>,
    ranker: Arc<dyn TextRanker>,
}

impl SkillSearchTool {
    /// 注入技能目录与文本排序端口。
    pub fn new(catalog: Arc<dyn SkillCatalog>, ranker: Arc<dyn TextRanker>) -> Self {
        Self { catalog, ranker }
    }
}

impl Tool for SkillSearchTool {
    fn name(&self) -> &str {
        tool_names::SKILL_SEARCH
    }

    fn description(&self) -> &str {
        TOOL_DESCRIPTION
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "maxLength": MAX_QUERY_CHARS,
                    "description": "可选：技能关键词；省略或留空时按名称列出模型可见技能"
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": MAX_SKILL_SEARCH_LIMIT,
                    "description": "最多返回的技能数量；默认使用配置 skills.search_default_limit"
                }
            },
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn capabilities(&self) -> ToolCapabilities {
        ToolCapabilities {
            read_only: true,
            mutating: false,
            network: false,
            process: false,
        }
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            if !context.settings.skills.enabled || !context.settings.skills.search_enabled {
                return Ok(ToolOutput::error(DISABLED));
            }
            let (query, limit) = parse_request(context, arguments)?;
            let Some(skills) = self.list_visible(context.cwd.clone()).await? else {
                return Ok(ToolOutput::error(CATALOG_UNAVAILABLE));
            };
            Ok(self.render_result(&skills, &query, limit))
        })
    }
}

impl SkillSearchTool {
    fn render_result(&self, skills: &[SkillMetadata], query: &str, limit: usize) -> ToolOutput {
        let total = skills.len();
        if total == 0 {
            return ToolOutput::success(NO_SKILLS);
        }
        let (matches, truncated) = self.select(skills, query, limit);
        if matches.is_empty() {
            return ToolOutput::success(format!(
                "{NO_MATCH_PREFIX}（共 {total} 个模型可见技能）。可尝试更宽泛的关键词，或省略 query 列出全部。"
            ));
        }
        let mut rendered = format!(
            "{RESULT_HEADER_PREFIX}{}{RESULT_HEADER_MIDDLE}{total}{RESULT_HEADER_SUFFIX}",
            matches.len()
        );
        for skill in &matches {
            append_skill_line(&mut rendered, skill);
        }
        if truncated {
            rendered.push_str(&format!(
                "\n{TRUNCATED_SUFFIX}{}{TRUNCATED_TAIL}",
                matches.len()
            ));
        }
        rendered.push('\n');
        rendered.push_str(UNTRUSTED_NOTICE);
        ToolOutput::success(rendered)
    }

    async fn list_visible(
        &self,
        cwd: std::path::PathBuf,
    ) -> Result<Option<Vec<SkillMetadata>>, ToolError> {
        let catalog = Arc::clone(&self.catalog);
        let listed = tokio::task::spawn_blocking(move || catalog.list(&cwd))
            .await
            .map_err(|error| ToolError::Io(error.to_string()))?;
        match listed {
            Ok(skills) => Ok(Some(
                skills
                    .into_iter()
                    .filter(|skill| !skill.disable_model_invocation)
                    .collect(),
            )),
            Err(crate::harness::skills::SkillError::Io(error)) => {
                tracing::warn!(error = %error, "技能目录扫描失败");
                Ok(None)
            }
            Err(error) => {
                tracing::warn!(error = %error, "技能目录扫描返回不可用错误");
                Ok(None)
            }
        }
    }

    fn select(
        &self,
        skills: &[SkillMetadata],
        query: &str,
        limit: usize,
    ) -> (Vec<SkillMetadata>, bool) {
        if query.is_empty() {
            let mut selected: Vec<SkillMetadata> = skills.iter().take(limit).cloned().collect();
            selected.sort_by(|left, right| left.name.cmp(&right.name));
            return (selected, skills.len() > limit);
        }
        let documents: Vec<SearchDocument> = skills
            .iter()
            .map(|skill| SearchDocument {
                id: skill.name.clone(),
                title: skill.name.clone(),
                description: skill.description.clone(),
                keywords: None,
            })
            .collect();
        let mut names: Vec<String> = self
            .ranker
            .rank(query, &documents, limit)
            .into_iter()
            .map(|hit| hit.id)
            .collect();
        if names.is_empty() {
            let needle = query.to_ascii_lowercase();
            names = skills
                .iter()
                .filter(|skill| {
                    skill.name.to_ascii_lowercase().contains(&needle)
                        || skill.description.to_ascii_lowercase().contains(&needle)
                })
                .map(|skill| skill.name.clone())
                .take(limit)
                .collect();
        }
        let selected: Vec<SkillMetadata> = names
            .iter()
            .filter_map(|name| skills.iter().find(|skill| skill.name == *name).cloned())
            .collect();
        let truncated = selected.len() == limit && skills.len() > limit;
        (selected, truncated)
    }
}

fn summarize(description: &str) -> String {
    let collapsed: String = description.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= MAX_SUMMARY_CHARS {
        return collapsed;
    }
    let mut truncated: String = collapsed.chars().take(MAX_SUMMARY_CHARS).collect();
    truncated.push('…');
    truncated
}

fn append_skill_line(rendered: &mut String, skill: &SkillMetadata) {
    rendered.push_str("\n- ");
    rendered.push_str(&skill.name);
    let summary = summarize(&skill.description);
    if !summary.is_empty() {
        rendered.push('：');
        rendered.push_str(&summary);
    }
}

fn parse_request(context: &ToolContext, arguments: Value) -> Result<(String, usize), ToolError> {
    let args: SkillSearchArgs = parse_arguments(arguments)?;
    let query = args.query.as_deref().unwrap_or_default().trim().to_owned();
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(ToolError::InvalidArguments(format!(
            "query 不能超过 {MAX_QUERY_CHARS} 个字符"
        )));
    }
    let limit = args
        .limit
        .unwrap_or(context.settings.skills.search_default_limit);
    if limit == 0 || limit > MAX_SKILL_SEARCH_LIMIT {
        return Err(ToolError::InvalidArguments(format!(
            "limit 必须在 1..={MAX_SKILL_SEARCH_LIMIT} 范围内"
        )));
    }
    Ok((query, limit))
}
