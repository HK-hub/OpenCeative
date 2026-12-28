//! Skill 索引渲染（渐进式披露第一层）：只输出名称与描述。

use super::types::SkillMetadata;

/// 技能索引头部说明；明确告诉模型正文需按需加载。
pub const SKILL_INDEX_HEADER: &str =
    "可用技能（需要时调用 load_skill 工具加载完整指令；未加载前不要臆测其内容）：";

/// 渲染技能索引。
pub fn render_skill_index(skills: &[SkillMetadata]) -> String {
    let mut rendered = String::from(SKILL_INDEX_HEADER);
    for skill in skills {
        rendered.push_str("\n- ");
        rendered.push_str(&skill.name);
        rendered.push('：');
        rendered.push_str(&skill.description);
    }
    rendered
}

/// 按 token 预算截取索引条目（至少保留第一条）。
pub fn within_token_budget<F>(
    skills: Vec<SkillMetadata>,
    max_tokens: u64,
    estimate: F,
) -> Vec<SkillMetadata>
where
    F: Fn(&str) -> u64,
{
    let mut used = estimate(SKILL_INDEX_HEADER);
    let mut kept = Vec::new();
    for skill in skills {
        let cost = estimate(&skill.name).saturating_add(estimate(&skill.description));
        if used.saturating_add(cost) > max_tokens && !kept.is_empty() {
            break;
        }
        used = used.saturating_add(cost);
        kept.push(skill);
    }
    kept
}
