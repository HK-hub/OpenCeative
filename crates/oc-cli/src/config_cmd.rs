//! 数据库配置中心 CLI 子命令。
//!
//! `config list/get/set/unset/history` 复用 `oc-core` 的 `ConfigService`，
//! 与未来 GUI `config.*` RPC 共用校验、作用域解析与审计逻辑。
//! 命令输出统一为 JSON，便于脚本与后续客户端复用。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::{Args, Subcommand, ValueEnum};
use oc_core::{
    ConfigFilter, ConfigResolver, ConfigScopeType, ConfigService, ConfigWrite,
    DefaultConfigValidator, EffectiveScope, Store, clamp_history_limit, parse_user_config_value,
};
use serde::Serialize;

use crate::ENV_DATABASE;

/// 默认操作者标识；GUI/SDK 调用时应传入各自来源。
const DEFAULT_ACTOR: &str = "cli";
/// `--scope` 的默认值字符串。
const DEFAULT_SCOPE: &str = "user";
/// `--limit 0` 表示使用配置中心默认上限。
const HISTORY_LIMIT_USE_DEFAULT: u32 = 0;

/// `config` 子命令入口参数。
#[derive(Debug, Args)]
pub(crate) struct ConfigArgs {
    /// 配置管理动作。
    #[command(subcommand)]
    command: ConfigCommand,
}

/// 配置中心支持的子动作。
#[derive(Debug, Subcommand)]
enum ConfigCommand {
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
struct DatabaseArgs {
    /// SQLite 数据库文件路径；不存在时自动创建。
    #[arg(
        long,
        env = ENV_DATABASE,
        value_name = "PATH",
        help = "SQLite 数据库文件路径"
    )]
    database: PathBuf,
}

/// `config list` 参数。
#[derive(Debug, Args)]
struct ConfigListArgs {
    #[command(flatten)]
    database: DatabaseArgs,
    /// 按分类过滤（如 execution/harness/provider/tools）。
    #[arg(long, value_name = "CATEGORY", help = "按配置分类过滤")]
    category: Option<String>,
    /// 按标签过滤（标签数组包含该值即命中）。
    #[arg(long, value_name = "TAG", help = "按配置标签过滤")]
    tag: Option<String>,
}

/// `config get` 参数；多个上下文参数可同时提供以计算最高优先级来源。
#[derive(Debug, Args)]
struct ConfigGetArgs {
    #[command(flatten)]
    database: DatabaseArgs,
    /// 配置键（如 execution.environment）。
    #[arg(value_name = "KEY", help = "配置键")]
    config_key: String,
    /// 当前项目 ID（用于匹配 project 作用域）。
    #[arg(long, value_name = "PROJECT_ID", help = "当前项目 ID")]
    project_id: Option<String>,
    /// 当前模式 ID（用于匹配 mode 作用域）。
    #[arg(long, value_name = "MODE", help = "当前模式 ID（如 code）")]
    mode: Option<String>,
    /// 当前 Agent Profile ID（用于匹配 agent_profile 作用域）。
    #[arg(long, value_name = "PROFILE_ID", help = "当前 Agent Profile ID")]
    agent_profile: Option<String>,
    /// 当前会话 ID（用于匹配 session 作用域）。
    #[arg(long, value_name = "SESSION_ID", help = "当前会话 ID")]
    session_id: Option<String>,
}

/// `config set` 作用域类型选项。
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum ScopeArg {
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
struct ConfigSetArgs {
    #[command(flatten)]
    database: DatabaseArgs,
    /// 配置键。
    #[arg(value_name = "KEY", help = "配置键")]
    config_key: String,
    /// 配置值：优先按 JSON 解析，失败时按普通字符串处理。
    #[arg(value_name = "VALUE", help = "配置值（JSON 或普通字符串）")]
    value: String,
    /// 写入作用域类型。
    #[arg(
        long,
        value_enum,
        default_value = DEFAULT_SCOPE,
        value_name = "SCOPE",
        help = "作用域类型（默认 user）"
    )]
    scope: ScopeArg,
    /// 作用域 ID；project/mode/agent_profile/session 必填。
    #[arg(
        long,
        default_value = "",
        value_name = "SCOPE_ID",
        help = "作用域 ID（project/mode/agent_profile/session 必填）"
    )]
    scope_id: String,
    /// 乐观并发期望版本；不传时不做 CAS 校验。
    #[arg(long, value_name = "VERSION", help = "乐观并发期望版本")]
    expected_version: Option<u64>,
    /// 操作者标识，写入审计历史。
    #[arg(
        long,
        default_value = DEFAULT_ACTOR,
        value_name = "ACTOR",
        help = "操作者标识（默认 cli）"
    )]
    actor: String,
    /// 本次变更说明，写入审计历史。
    #[arg(long, value_name = "REASON", help = "变更说明")]
    reason: Option<String>,
}

/// `config unset` 参数。
#[derive(Debug, Args)]
struct ConfigUnsetArgs {
    #[command(flatten)]
    database: DatabaseArgs,
    /// 配置键。
    #[arg(value_name = "KEY", help = "配置键")]
    config_key: String,
    /// 待删除覆盖值的作用域类型。
    #[arg(
        long,
        value_enum,
        default_value = DEFAULT_SCOPE,
        value_name = "SCOPE",
        help = "作用域类型（默认 user）"
    )]
    scope: ScopeArg,
    /// 作用域 ID；project/mode/agent_profile/session 必填。
    #[arg(
        long,
        default_value = "",
        value_name = "SCOPE_ID",
        help = "作用域 ID（project/mode/agent_profile/session 必填）"
    )]
    scope_id: String,
}

/// `config history` 参数。
#[derive(Debug, Args)]
struct ConfigHistoryArgs {
    #[command(flatten)]
    database: DatabaseArgs,
    /// 配置键。
    #[arg(value_name = "KEY", help = "配置键")]
    config_key: String,
    /// 最多返回的历史条数；0 表示使用默认上限。
    #[arg(
        long,
        default_value_t = HISTORY_LIMIT_USE_DEFAULT,
        value_name = "LIMIT",
        help = "最多返回的历史条数（0 表示使用默认上限）"
    )]
    limit: u32,
}

/// 删除配置覆盖值后的 JSON 输出结构。
#[derive(Debug, Serialize)]
struct UnsetResult<'a> {
    config_key: &'a str,
    scope_type: ConfigScopeType,
    scope_id: &'a str,
    removed: bool,
}

/// 执行 `config` 子命令。
pub(crate) async fn run(args: ConfigArgs) -> Result<(), Box<dyn std::error::Error>> {
    match args.command {
        ConfigCommand::List(args) => run_list(args).await,
        ConfigCommand::Get(args) => run_get(args).await,
        ConfigCommand::Set(args) => run_set(args).await,
        ConfigCommand::Unset(args) => run_unset(args).await,
        ConfigCommand::History(args) => run_history(args).await,
    }
}

async fn run_list(args: ConfigListArgs) -> Result<(), Box<dyn std::error::Error>> {
    let service = open_service(&args.database.database).await?;
    let definitions = service
        .list_definitions(ConfigFilter {
            category: args.category,
            tag: args.tag,
        })
        .await?;
    print_json(&definitions)
}

async fn run_get(args: ConfigGetArgs) -> Result<(), Box<dyn std::error::Error>> {
    let service = open_service(&args.database.database).await?;
    let scope = EffectiveScope {
        project_id: args.project_id,
        mode: args.mode,
        agent_profile: args.agent_profile,
        session_id: args.session_id,
    };
    let resolved = service.resolve(&args.config_key, &scope).await?;
    print_json(&resolved)
}

async fn run_set(args: ConfigSetArgs) -> Result<(), Box<dyn std::error::Error>> {
    let service = open_service(&args.database.database).await?;
    let stored = service
        .set(ConfigWrite {
            config_key: args.config_key,
            scope_type: args.scope.into(),
            scope_id: args.scope_id,
            value: parse_user_config_value(&args.value),
            expected_version: args.expected_version,
            actor: args.actor,
            reason: args.reason,
        })
        .await?;
    print_json(&stored)
}

async fn run_unset(args: ConfigUnsetArgs) -> Result<(), Box<dyn std::error::Error>> {
    let service = open_service(&args.database.database).await?;
    let removed = service
        .unset(&args.config_key, args.scope.into(), &args.scope_id)
        .await?;
    print_json(&UnsetResult {
        config_key: &args.config_key,
        scope_type: args.scope.into(),
        scope_id: &args.scope_id,
        removed,
    })
}

async fn run_history(args: ConfigHistoryArgs) -> Result<(), Box<dyn std::error::Error>> {
    let service = open_service(&args.database.database).await?;
    let history = service
        .history(&args.config_key, clamp_history_limit(args.limit))
        .await?;
    print_json(&history)
}

async fn open_service(database: &Path) -> Result<ConfigService, Box<dyn std::error::Error>> {
    let store = Store::open(database).await?;
    Ok(ConfigService::new(
        Arc::new(store),
        Arc::new(DefaultConfigValidator),
    ))
}

fn print_json<T: Serialize>(value: &T) -> Result<(), Box<dyn std::error::Error>> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}
