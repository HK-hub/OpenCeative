//! 内置子代理类型（general-purpose / explore / plan）与只读工具白名单。

use oc_protocol::tools;

use super::types::{DEFAULT_SUBAGENT_TYPE, SubagentProfile};

/// 只读探索类型名称。
pub const PROFILE_EXPLORE: &str = "explore";
/// 只读规划类型名称。
pub const PROFILE_PLAN: &str = "plan";

/// 只读 profile 允许使用的工具白名单（不含写入、命令、委派工具）。
pub(crate) const READ_ONLY_TOOLS: [&str; 10] = [
    tools::READ_FILE,
    tools::LIST_DIR,
    tools::GLOB,
    tools::GREP,
    tools::WEB_FETCH,
    tools::WEB_SEARCH,
    tools::MEMORY_SEARCH,
    tools::LOAD_SKILL,
    tools::TOOL_SEARCH,
    tools::SKILL_SEARCH,
];

/// 构造内置子代理类型集合（按名称排序）。
pub fn builtin_profiles() -> Vec<SubagentProfile> {
    vec![
        SubagentProfile {
            name: DEFAULT_SUBAGENT_TYPE.to_owned(),
            description:
                "通用子代理：可在工作区内读写文件并执行多步骤任务，返回简洁可验证的结论摘要（默认类型）"
                    .to_owned(),
            prompt_template: include_str!("templates/general_purpose.md").to_owned(),
            allowed_tools: None,
            model: None,
            max_model_calls: None,
        },
        SubagentProfile {
            name: PROFILE_EXPLORE.to_owned(),
            description: "只读探索子代理：定位文件、符号与证据（路径:行号），不修改任何文件"
                .to_owned(),
            prompt_template: include_str!("templates/explore.md").to_owned(),
            allowed_tools: Some(read_only_tool_names()),
            model: None,
            max_model_calls: None,
        },
        SubagentProfile {
            name: PROFILE_PLAN.to_owned(),
            description: "规划子代理：只读分析并产出分步实现计划、涉及文件、风险与验证方式，不修改文件"
                .to_owned(),
            prompt_template: include_str!("templates/plan.md").to_owned(),
            allowed_tools: Some(read_only_tool_names()),
            model: None,
            max_model_calls: None,
        },
    ]
}

fn read_only_tool_names() -> Vec<String> {
    READ_ONLY_TOOLS
        .iter()
        .map(|name| (*name).to_owned())
        .collect()
}
