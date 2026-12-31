//! 基线种子：配置化命令 Hook、监听器超时/失败策略与上下文/反馈上限。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_HOOKS_COMMANDS, KEY_HOOKS_ENABLED, KEY_HOOKS_LISTENER_FAILURE_MODE,
    KEY_HOOKS_LISTENER_TIMEOUT_MS, KEY_HOOKS_MAX_BACKGROUND_TASKS, KEY_HOOKS_MAX_CONTEXT_CHARS,
    KEY_HOOKS_PARALLEL_LISTENERS, KEY_HOOKS_STOP_FEEDBACK_MAX_CHARS,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    vec![
        SeedConfig {
            key: KEY_HOOKS_COMMANDS,
            category: "hooks",
            tags_json: r#"["hooks","commands","lifecycle"]"#,
            value_type: "json",
            default_value_json: "[]",
            description: "命令 Hook 配置数组：id、enabled、events、matcher、command(argv)、timeout_ms、cwd、env、failure_mode、max_output_bytes、mode(blocking|background)",
            constraints_json: "{}",
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_HOOKS_ENABLED,
            category: "hooks",
            tags_json: r#"["hooks","enabled","lifecycle"]"#,
            value_type: "boolean",
            default_value_json: "true",
            description: "Hook 总开关；关闭后不执行监听器、命令 Hook 与审计",
            constraints_json: "{}",
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_HOOKS_PARALLEL_LISTENERS,
            category: "hooks",
            tags_json: r#"["hooks","listener","parallel"]"#,
            value_type: "boolean",
            default_value_json: "true",
            description: "阻塞监听器是否并发执行并按注册顺序聚合；false 时按注册顺序串行执行",
            constraints_json: "{}",
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_HOOKS_MAX_BACKGROUND_TASKS,
            category: "hooks",
            tags_json: r#"["hooks","background","limit"]"#,
            value_type: "integer",
            default_value_json: "16",
            description: "同时运行的后台监听器/命令 Hook 任务上限（1..=256）",
            constraints_json: r#"{"min":1,"max":256}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_HOOKS_MAX_CONTEXT_CHARS,
            category: "hooks",
            tags_json: r#"["hooks","context","limit"]"#,
            value_type: "integer",
            default_value_json: "16000",
            description: "单条 Hook 附加上下文写入系统提示前的最大字符数（1..=1000000）",
            constraints_json: r#"{"min":1,"max":1000000}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_HOOKS_LISTENER_TIMEOUT_MS,
            category: "hooks",
            tags_json: r#"["hooks","timeout","listener"]"#,
            value_type: "duration_ms",
            default_value_json: "10000",
            description: "进程内 Hook 监听器单次事件执行超时毫秒数（1..=600000）",
            constraints_json: r#"{"min":1,"max":600000}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_HOOKS_LISTENER_FAILURE_MODE,
            category: "hooks",
            tags_json: r#"["hooks","failure","listener"]"#,
            value_type: "enum",
            default_value_json: r#""continue""#,
            description: "阻塞监听器超时后的处理策略：continue 放行并记录，block 按阻断 fail-closed 处理",
            constraints_json: r#"{"allowed_values":["continue","block"]}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_HOOKS_STOP_FEEDBACK_MAX_CHARS,
            category: "hooks",
            tags_json: r#"["hooks","stop","limit"]"#,
            value_type: "integer",
            default_value_json: "4000",
            description: "Stop Hook 反馈注入续跑消息前的最大字符数（1..=100000）",
            constraints_json: r#"{"min":1,"max":100000}"#,
            is_secret_ref: false,
        },
    ]
}
