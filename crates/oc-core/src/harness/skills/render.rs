//! Skill 索引渲染（渐进式披露第一层）：只输出名称与描述。

use super::types::SkillMetadata;

/// 技能索引头部说明；明确告诉模型正文需按需加载。
pub const SKILL_INDEX_HEADER: &str =
    "可用技能（需要时调用 load_skill 工具加载完整指令；未加载前不要臆测其内容）：";
/// 技能索引省略提示前缀。
const SKILL_OMITTED_PREFIX: &str = "\n（另有 ";
/// 技能索引省略提示中段。
const SKILL_OMITTED_MIDDLE: &str = " 个技能因索引预算未列出，可调用 ";
/// 技能索引省略提示后缀。
const SKILL_OMITTED_SUFFIX: &str = " 查找）";

/// 按 token 预算筛选后的技能索引与省略数量。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkillIndexSelection {
    /// 进入索引入口的技能元数据。
    pub skills: Vec<SkillMetadata>,
    /// 因预算未列出的技能数量。
    pub omitted: usize,
}

/// 渲染技能索引。
pub fn render_skill_index(skills: &[SkillMetadata], omitted: usize) -> String {
    let mut rendered = String::from(SKILL_INDEX_HEADER);
    for skill in skills {
        rendered.push_str("\n- ");
        rendered.push_str(&skill.name);
        rendered.push('：');
        rendered.push_str(&skill.description);
    }
    if omitted > 0 {
        rendered.push_str(SKILL_OMITTED_PREFIX);
        rendered.push_str(&omitted.to_string());
        rendered.push_str(SKILL_OMITTED_MIDDLE);
        rendered.push_str(oc_protocol::tools::SKILL_SEARCH);
        rendered.push_str(SKILL_OMITTED_SUFFIX);
    }
    rendered
}

/// 按 token 预算截取索引条目（至少保留第一条），并统计省略数量。
pub fn within_token_budget<F>(
    skills: Vec<SkillMetadata>,
    max_tokens: u64,
    estimate: F,
) -> SkillIndexSelection
where
    F: Fn(&str) -> u64,
{
    let total = skills.len();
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
    let omitted = total.saturating_sub(kept.len());
    SkillIndexSelection {
        skills: kept,
        omitted,
    }
}
