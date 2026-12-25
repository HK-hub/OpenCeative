//! 配置子命令执行、JSON 输出与配置服务打开。

use std::path::Path;
use std::sync::Arc;

use oc_core::{
    ConfigFilter, ConfigResolver, ConfigScopeType, ConfigService, ConfigWrite,
    DefaultConfigValidator, EffectiveScope, SqliteDatabase, clamp_history_limit,
    parse_user_config_value,
};
use serde::Serialize;

use super::args::{
    ConfigArgs, ConfigCommand, ConfigGetArgs, ConfigHistoryArgs, ConfigListArgs, ConfigSetArgs,
    ConfigUnsetArgs,
};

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
    let database = SqliteDatabase::open(database).await?;
    let repositories = database.repositories();
    Ok(ConfigService::new(
        repositories.configs,
        Arc::new(DefaultConfigValidator),
    ))
}

fn print_json<T: Serialize>(value: &T) -> Result<(), Box<dyn std::error::Error>> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}
