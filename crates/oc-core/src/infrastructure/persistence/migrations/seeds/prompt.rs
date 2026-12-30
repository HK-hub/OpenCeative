//! 基线种子：五模式身份提示词与装配模板，以及 AskUserQuestion 交互配置。

use std::sync::LazyLock;

use crate::harness::prompts::PromptIdentityType;

use super::config::SeedConfig;

pub(super) fn seeds() -> Vec<SeedConfig> {
    PROMPT_SEEDS.clone()
}

static PROMPT_SEEDS: LazyLock<Vec<SeedConfig>> = LazyLock::new(build_seeds);

fn build_seeds() -> Vec<SeedConfig> {
    let mut seeds = Vec::with_capacity(12);
    for identity in PromptIdentityType::ALL {
        seeds.push(SeedConfig {
            key: identity.identity_key(),
            category: "prompt",
            tags_json: r#"["prompt","identity","configurable"]"#,
            value_type: "string",
            default_value_json: leak_json(identity.default_identity()),
            description: leak(format!(
                "{}模式内置身份提示词（可被用户/项目/模式作用域覆盖）",
                identity.id()
            )),
            constraints_json: "{}",
            is_secret_ref: false,
        });
        seeds.push(SeedConfig {
            key: identity.assembly_key(),
            category: "prompt",
            tags_json: r#"["prompt","assembly","template","configurable"]"#,
            value_type: "string",
            default_value_json: leak_json(identity.default_assembly_template()),
            description: leak(format!(
                "{}模式系统提示词装配模板（占位符：identity/style/tools/skills/workspace/platform/project_instructions/user_identity）",
                identity.id()
            )),
            constraints_json: "{}",
            is_secret_ref: false,
        });
    }
    seeds.push(SeedConfig {
        key: crate::config_system::KEY_QUESTION_ENABLED,
        category: "question",
        tags_json: r#"["question","interaction","tools"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否启用 ask_user_question 用户提问工具",
        constraints_json: "{}",
        is_secret_ref: false,
    });
    seeds.push(SeedConfig {
        key: crate::config_system::KEY_QUESTION_TIMEOUT_MS,
        category: "question",
        tags_json: r#"["question","interaction","timeout"]"#,
        value_type: "duration_ms",
        default_value_json: "0",
        description: "ask_user_question 等待用户回答的超时毫秒数；0 表示不超时（默认），非 0 时范围 1000..=86400000",
        constraints_json: r#"{"min":0,"max":86400000}"#,
        is_secret_ref: false,
    });
    seeds
}

fn leak_json(value: &str) -> &'static str {
    leak(serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned()))
}

fn leak(value: String) -> &'static str {
    Box::leak(value.into_boxed_str())
}
