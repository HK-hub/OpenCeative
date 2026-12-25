//! 配置子命令及其参数定义。

use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};
use oc_core::ConfigScopeType;

use crate::ENV_DATABASE;

const DEFAULT_ACTOR: &str = "cli";
const DEFAULT_SCOPE: &str = "user";
const HISTORY_LIMIT_USE_DEFAULT: u32 = 0;

/// `config` 子命令入口参数。
#[derive(Debug, Args)]
pub(crate) struct ConfigArgs {
    /// 配置管理动作。
    #[command(subcommand)]
    pub(crate) command: ConfigCommand,
}

/// 配置中心支持的子动作。
#[derive(Debug, Subcommand)]
pub(crate) enum ConfigCommand {
    /// 列出配置定义（可按分类/标签过滤）。
    List(ConfigListArgs),
    /// 按当前作用域上下文解析单个配置的有效值与来源。
    Get(ConfigGetArgs),
    /// 写入某个作用域的配置覆盖值。
    Set(ConfigSetArgs),
    /// 删除某个作用域的配置覆盖值。
    Unset(ConfigUnsetArgs),
    /// 查询配置变更历史。
    History(ConfigHistoryArgs),
}

/// 各子命令共享的数据库参数。
#[derive(Debug, Args)]
pub(crate) struct DatabaseArgs {
    /// SQLite 数据库文件路径；不存在时自动创建。
    #[arg(
        long,
        env = ENV_DATABASE,
        value_name = "PATH",
        help = "SQLite 数据库文件路径"
    )]
    pub(crate) database: PathBuf,
}

/// `config list` 参数。
#[derive(Debug, Args)]
pub(crate) struct ConfigListArgs {
    #[command(flatten)]
    pub(crate) database: DatabaseArgs,
    /// 按分类过滤（如 execution/harness/provider/tools）。
    #[arg(long, value_name = "CATEGORY", help = "按配置分类过滤")]
    pub(crate) category: Option<String>,
    /// 按标签过滤（标签数组包含该值即命中）。
    #[arg(long, value_name = "TAG", help = "按配置标签过滤")]
    pub(crate) tag: Option<String>,
}

/// `config get` 参数；多个上下文参数可同时提供以计算最高优先级来源。
#[derive(Debug, Args)]
pub(crate) struct ConfigGetArgs {
    #[command(flatten)]
    pub(crate) database: DatabaseArgs,
    /// 配置键（如 execution.environment）。
    #[arg(value_name = "KEY", help = "配置键")]
    pub(crate) config_key: String,
    /// 当前项目 ID（用于匹配 project 作用域）。
    #[arg(long, value_name = "PROJECT_ID", help = "当前项目 ID")]
    pub(crate) project_id: Option<String>,
    /// 当前模式 ID（用于匹配 mode 作用域）。
    #[arg(long, value_name = "MODE", help = "当前模式 ID（如 code）")]
    pub(crate) mode: Option<String>,
    /// 当前 Agent Profile ID（用于匹配 agent_profile 作用域）。
    #[arg(long, value_name = "PROFILE_ID", help = "当前 Agent Profile ID")]
    pub(crate) agent_profile: Option<String>,
    /// 当前会话 ID（用于匹配 session 作用域）。
    #[arg(long, value_name = "SESSION_ID", help = "当前会话 ID")]
    pub(crate) session_id: Option<String>,
}

/// `config set` 作用域类型选项。
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum ScopeArg {
    /// 系统作用域（只读，会被服务端拒绝）。
    System,
    /// 用户作用域。
    User,
    /// 项目作用域，需要 `--scope-id`。
    Project,
    /// 模式作用域，需要 `--scope-id`。
    Mode,
    /// Agent Profile 作用域，需要 `--scope-id`。
    AgentProfile,
    /// 单会话作用域，需要 `--scope-id`。
    Session,
}

impl From<ScopeArg> for ConfigScopeType {
    fn from(value: ScopeArg) -> Self {
        match value {
            ScopeArg::System => Self::System,
            ScopeArg::User => Self::User,
            ScopeArg::Project => Self::Project,
            ScopeArg::Mode => Self::Mode,
            ScopeArg::AgentProfile => Self::AgentProfile,
            ScopeArg::Session => Self::Session,
        }
    }
}

/// `config set` 参数。
#[derive(Debug, Args)]
pub(crate) struct ConfigSetArgs {
    #[command(flatten)]
    pub(crate) database: DatabaseArgs,
    /// 配置键。
    #[arg(value_name = "KEY", help = "配置键")]
    pub(crate) config_key: String,
    /// 配置值：优先按 JSON 解析，失败时按普通字符串处理。
    #[arg(value_name = "VALUE", help = "配置值（JSON 或普通字符串）")]
    pub(crate) value: String,
    /// 写入作用域类型。
    #[arg(
        long,
        value_enum,
        default_value = DEFAULT_SCOPE,
        value_name = "SCOPE",
        help = "作用域类型（默认 user）"
    )]
    pub(crate) scope: ScopeArg,
    /// 作用域 ID；project/mode/agent_profile/session 必填。
    #[arg(
        long,
        default_value = "",
        value_name = "SCOPE_ID",
        help = "作用域 ID（project/mode/agent_profile/session 必填）"
    )]
    pub(crate) scope_id: String,
    /// 乐观并发期望版本；不传时不做 CAS 校验。
    #[arg(long, value_name = "VERSION", help = "乐观并发期望版本")]
    pub(crate) expected_version: Option<u64>,
    /// 操作者标识，写入审计历史。
    #[arg(
        long,
        default_value = DEFAULT_ACTOR,
        value_name = "ACTOR",
        help = "操作者标识（默认 cli）"
    )]
    pub(crate) actor: String,
    /// 本次变更说明，写入审计历史。
    #[arg(long, value_name = "REASON", help = "变更说明")]
    pub(crate) reason: Option<String>,
}

/// `config unset` 参数。
#[derive(Debug, Args)]
pub(crate) struct ConfigUnsetArgs {
    #[command(flatten)]
    pub(crate) database: DatabaseArgs,
    /// 配置键。
    #[arg(value_name = "KEY", help = "配置键")]
    pub(crate) config_key: String,
    /// 待删除覆盖值的作用域类型。
    #[arg(
        long,
        value_enum,
        default_value = DEFAULT_SCOPE,
        value_name = "SCOPE",
        help = "作用域类型（默认 user）"
    )]
    pub(crate) scope: ScopeArg,
    /// 作用域 ID；project/mode/agent_profile/session 必填。
    #[arg(
        long,
        default_value = "",
        value_name = "SCOPE_ID",
        help = "作用域 ID（project/mode/agent_profile/session 必填）"
    )]
    pub(crate) scope_id: String,
}

/// `config history` 参数。
#[derive(Debug, Args)]
pub(crate) struct ConfigHistoryArgs {
    #[command(flatten)]
    pub(crate) database: DatabaseArgs,
    /// 配置键。
    #[arg(value_name = "KEY", help = "配置键")]
    pub(crate) config_key: String,
    /// 最多返回的历史条数；0 表示使用默认上限。
    #[arg(
        long,
        default_value_t = HISTORY_LIMIT_USE_DEFAULT,
        value_name = "LIMIT",
        help = "最多返回的历史条数（0 表示使用默认上限）"
    )]
    pub(crate) limit: u32,
}
