//! SQLite 持久化适配器：SeaORM 连接、迁移与仓储装配。
//!
//! 应用层只依赖 `domain::repositories` 中的接口；本模块提供基于 SeaORM 的
//! 实现，并通过 `Store` 门面保留旧调用方兼容，门面自身不包含 SQL。

pub mod entities;
pub mod mappers;
pub mod migrations;
pub mod repositories;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sea_orm::sqlx::sqlite::SqliteJournalMode;
use sea_orm::{ConnectOptions, Database, DatabaseConnection};

impl From<sea_orm::DbErr> for StoreError {
    fn from(error: sea_orm::DbErr) -> Self {
        Self::Database(error.to_string())
    }
}

use crate::config_system::{
    ConfigDefinition, ConfigError, ConfigFilter, ConfigHistoryEntry, ConfigScopeType, ConfigValue,
    ConfigWrite,
};
use crate::domain::error::StoreError;
use crate::domain::models::{OutboxEvent, RunSnapshot, SpillRef};
use crate::domain::repositories::{
    ApprovalRepository, CompactionRepository, ConfigRepository, ControllerLeaseRepository,
    EventRepository, MessageRepository, OutboxRepository, ProjectRepository, RepoFuture,
    Repositories, RunSnapshotRepository, SessionRepository, SpillRepository,
};
use crate::infrastructure::persistence::repositories::{
    SqliteApprovalRepository, SqliteCompactionRepository, SqliteConfigRepository,
    SqliteControllerLeaseRepository, SqliteEventRepository, SqliteMessageRepository,
    SqliteOutboxRepository, SqliteProjectRepository, SqliteRunSnapshotRepository,
    SqliteSessionRepository, SqliteSpillRepository,
};

use oc_protocol::{
    Compaction, ControllerClaimResult, ControllerMutationResult, CreateSessionParams, Event,
    EventKind, ListEventsResult, MessageNode, MessageRole, Project, Session, ToolCallSpec,
};
use serde_json::Value;

const SQLITE_MEMORY_URL: &str = "sqlite::memory:";
const SQLITE_FILE_URL_PLACEHOLDER: &str = "sqlite://opencreative";
const SQLITE_BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// SQLite 数据库句柄：单连接池串行化写入并执行迁移。
#[derive(Clone)]
pub struct SqliteDatabase {
    connection: DatabaseConnection,
}

impl SqliteDatabase {
    /// 打开或创建 SQLite 文件数据库并执行全部迁移。
    pub async fn connect(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref();
        if path == Path::new(":memory:") {
            return Self::open_in_memory().await;
        }
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        Self::connect_with_options(Some(path.to_path_buf())).await
    }

    /// 打开仅用于测试或临时运行的内存数据库。
    pub async fn open_in_memory() -> Result<Self, StoreError> {
        Self::connect_with_options(None).await
    }

    async fn connect_with_options(path: Option<PathBuf>) -> Result<Self, StoreError> {
        let url = if path.is_some() {
            SQLITE_FILE_URL_PLACEHOLDER
        } else {
            SQLITE_MEMORY_URL
        };
        let mut options = ConnectOptions::new(url);
        options
            .max_connections(1)
            .min_connections(1)
            .sqlx_logging(false);
        let filename = path;
        options.map_sqlx_sqlite_opts(move |opts| match &filename {
            Some(path) => opts
                .filename(path)
                .create_if_missing(true)
                .journal_mode(SqliteJournalMode::Wal)
                .foreign_keys(true)
                .busy_timeout(SQLITE_BUSY_TIMEOUT),
            None => opts.foreign_keys(true).busy_timeout(SQLITE_BUSY_TIMEOUT),
        });
        let connection = Database::connect(options).await?;
        migrations::run_migrations(&connection).await?;
        Ok(Self { connection })
    }

    /// 返回底层 SeaORM 连接，供仓储实现与契约测试使用。
    pub fn connection(&self) -> &DatabaseConnection {
        &self.connection
    }

    /// 构造一组绑定到本数据库的仓储实现。
    pub fn repositories(&self) -> Repositories {
        build_repositories(self.connection.clone())
    }
}

fn build_repositories(connection: DatabaseConnection) -> Repositories {
    Repositories {
        projects: Arc::new(SqliteProjectRepository::new(connection.clone()))
            as Arc<dyn ProjectRepository>,
        sessions: Arc::new(SqliteSessionRepository::new(connection.clone()))
            as Arc<dyn SessionRepository>,
        controllers: Arc::new(SqliteControllerLeaseRepository::new(connection.clone()))
            as Arc<dyn ControllerLeaseRepository>,
        messages: Arc::new(SqliteMessageRepository::new(connection.clone()))
            as Arc<dyn MessageRepository>,
        events: Arc::new(SqliteEventRepository::new(connection.clone()))
            as Arc<dyn EventRepository>,
        compactions: Arc::new(SqliteCompactionRepository::new(connection.clone()))
            as Arc<dyn CompactionRepository>,
        configs: Arc::new(SqliteConfigRepository::new(connection.clone()))
            as Arc<dyn ConfigRepository>,
        run_snapshots: Arc::new(SqliteRunSnapshotRepository::new(connection.clone()))
            as Arc<dyn RunSnapshotRepository>,
        spills: Arc::new(SqliteSpillRepository::new(connection.clone()))
            as Arc<dyn SpillRepository>,
        outbox: Arc::new(SqliteOutboxRepository::new(connection.clone()))
            as Arc<dyn OutboxRepository>,
        approvals: Arc::new(SqliteApprovalRepository::new(connection))
            as Arc<dyn ApprovalRepository>,
    }
}

/// 持久化组合门面：持有数据库句柄与仓储集合，方法只做转发。
///
/// 新代码应直接依赖 `Repositories` 中的仓储接口；门面仅用于 CLI 与
/// 旧测试的兼容入口。
#[derive(Clone)]
pub struct Store {
    database: SqliteDatabase,
    repositories: Repositories,
}

impl Store {
    /// 打开或创建 SQLite 文件数据库。
    pub async fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let database = SqliteDatabase::connect(path).await?;
        let repositories = database.repositories();
        Ok(Self {
            database,
            repositories,
        })
    }

    /// 打开内存数据库，仅用于测试与临时运行。
    pub async fn open_in_memory() -> Result<Self, StoreError> {
        let database = SqliteDatabase::open_in_memory().await?;
        let repositories = database.repositories();
        Ok(Self {
            database,
            repositories,
        })
    }

    /// 返回底层数据库句柄。
    pub fn database(&self) -> &SqliteDatabase {
        &self.database
    }

    /// 返回已装配的仓储集合。
    pub fn repositories(&self) -> &Repositories {
        &self.repositories
    }

    /// 注册或复用项目目录。
    pub async fn add_project(&self, path: String, name: String) -> Result<Project, StoreError> {
        self.repositories.projects.add_project(path, name).await
    }

    /// 列出全部项目。
    pub async fn list_projects(&self) -> Result<Vec<Project>, StoreError> {
        self.repositories.projects.list_projects().await
    }

    /// 创建会话。
    pub async fn create_session(&self, params: CreateSessionParams) -> Result<Session, StoreError> {
        self.repositories.sessions.create_session(params).await
    }

    /// 按标识读取会话。
    pub async fn get_session(&self, session_id: &str) -> Result<Option<Session>, StoreError> {
        self.repositories.sessions.get_session(session_id).await
    }

    /// 列出全部会话。
    pub async fn list_sessions(&self) -> Result<Vec<Session>, StoreError> {
        self.repositories.sessions.list_sessions().await
    }

    /// 申请 controller 租约。
    pub async fn claim_controller(
        &self,
        session_id: &str,
        client_id: &str,
    ) -> Result<ControllerClaimResult, StoreError> {
        self.repositories
            .controllers
            .claim_controller(session_id, client_id)
            .await
    }

    /// 释放 controller 租约。
    pub async fn release_controller(
        &self,
        session_id: &str,
        client_id: &str,
        lease_epoch: u64,
    ) -> Result<ControllerMutationResult, StoreError> {
        self.repositories
            .controllers
            .release_controller(session_id, client_id, lease_epoch)
            .await
    }

    /// 移交 controller 租约。
    pub async fn transfer_controller(
        &self,
        session_id: &str,
        from_client_id: &str,
        to_client_id: &str,
        lease_epoch: u64,
    ) -> Result<ControllerMutationResult, StoreError> {
        self.repositories
            .controllers
            .transfer_controller(session_id, from_client_id, to_client_id, lease_epoch)
            .await
    }

    /// 读取事件页。
    pub async fn list_events(
        &self,
        session_id: &str,
        after_seq: u64,
        limit: u32,
    ) -> Result<ListEventsResult, StoreError> {
        self.repositories
            .events
            .list_events(session_id, after_seq, limit)
            .await
    }

    /// 统计会话数量。
    pub async fn session_count(&self) -> Result<u64, StoreError> {
        self.repositories.sessions.session_count().await
    }

    /// 追加消息。
    pub async fn append_message(
        &self,
        session_id: &str,
        role: MessageRole,
        content: String,
        tool_calls: Vec<ToolCallSpec>,
        tool_call_id: Option<String>,
    ) -> Result<MessageNode, StoreError> {
        self.repositories
            .messages
            .append_message(session_id, role, content, tool_calls, tool_call_id)
            .await
    }

    /// 列出会话消息。
    pub async fn list_messages(&self, session_id: &str) -> Result<Vec<MessageNode>, StoreError> {
        self.repositories.messages.list_messages(session_id).await
    }

    /// 追加事件。
    pub async fn append_event(
        &self,
        session_id: &str,
        kind: EventKind,
        payload: Value,
    ) -> Result<Event, StoreError> {
        self.repositories
            .events
            .append_event(session_id, kind, payload)
            .await
    }

    /// 校验 controller 租约。
    pub async fn validate_controller(
        &self,
        session_id: &str,
        client_id: &str,
        lease_epoch: u64,
    ) -> Result<bool, StoreError> {
        self.repositories
            .controllers
            .validate_controller(session_id, client_id, lease_epoch)
            .await
    }

    /// 追加压缩记录。
    pub async fn append_compaction(
        &self,
        session_id: &str,
        compaction: Compaction,
    ) -> Result<(), StoreError> {
        self.repositories
            .compactions
            .append_compaction(session_id, compaction)
            .await
    }

    /// 读取最近一次压缩。
    pub async fn latest_compaction(
        &self,
        session_id: &str,
    ) -> Result<Option<Compaction>, StoreError> {
        self.repositories
            .compactions
            .latest_compaction(session_id)
            .await
    }

    /// 读取配置定义。
    pub async fn config_get_definition(
        &self,
        config_key: String,
    ) -> Result<Option<ConfigDefinition>, ConfigError> {
        self.repositories.configs.get_definition(&config_key).await
    }

    /// 列出配置定义。
    pub async fn config_list_definitions(
        &self,
        filter: ConfigFilter,
    ) -> Result<Vec<ConfigDefinition>, ConfigError> {
        self.repositories.configs.list_definitions(filter).await
    }

    /// 读取配置值。
    pub async fn config_get_value(
        &self,
        config_key: String,
        scope_type: ConfigScopeType,
        scope_id: String,
    ) -> Result<Option<ConfigValue>, ConfigError> {
        self.repositories
            .configs
            .get_value(&config_key, scope_type, &scope_id)
            .await
    }

    /// 列出配置值。
    pub async fn config_list_values(
        &self,
        config_key: String,
    ) -> Result<Vec<ConfigValue>, ConfigError> {
        self.repositories.configs.list_values(&config_key).await
    }

    /// 写入配置值。
    pub async fn config_set_value(&self, write: ConfigWrite) -> Result<ConfigValue, ConfigError> {
        self.repositories.configs.set_value(write).await
    }

    /// 删除配置值。
    pub async fn config_delete_value(
        &self,
        config_key: String,
        scope_type: ConfigScopeType,
        scope_id: String,
    ) -> Result<bool, ConfigError> {
        self.repositories
            .configs
            .delete_value(&config_key, scope_type, &scope_id)
            .await
    }

    /// 查询配置历史。
    pub async fn config_history(
        &self,
        config_key: String,
        limit: u32,
    ) -> Result<Vec<ConfigHistoryEntry>, ConfigError> {
        self.repositories.configs.history(&config_key, limit).await
    }

    /// 保存运行快照。
    pub async fn save_run_snapshot(&self, snapshot: RunSnapshot) -> Result<(), StoreError> {
        self.repositories.run_snapshots.save(snapshot).await
    }

    /// 读取运行快照。
    pub async fn load_run_snapshot(&self, run_id: &str) -> Result<Option<RunSnapshot>, StoreError> {
        self.repositories.run_snapshots.load(run_id).await
    }

    /// 列出未完成运行快照。
    pub async fn list_incomplete_run_snapshots(&self) -> Result<Vec<RunSnapshot>, StoreError> {
        self.repositories.run_snapshots.list_incomplete().await
    }

    /// 保存溢出内容。
    pub async fn save_spill(
        &self,
        session_id: Option<String>,
        tool_name: &str,
        content: String,
    ) -> Result<SpillRef, StoreError> {
        self.repositories
            .spills
            .save(session_id.as_deref(), tool_name, content)
            .await
    }

    /// 读取溢出内容。
    pub async fn load_spill(&self, id: &str) -> Result<Option<String>, StoreError> {
        self.repositories.spills.load(id).await
    }

    /// 列出待投递 Outbox 事件。
    pub async fn list_pending_outbox(&self, limit: u32) -> Result<Vec<OutboxEvent>, StoreError> {
        self.repositories.outbox.list_pending(limit).await
    }

    /// 标记 Outbox 事件已投递。
    pub async fn mark_outbox_dispatched(&self, id: i64) -> Result<(), StoreError> {
        self.repositories.outbox.mark_dispatched(id).await
    }
}

impl ConfigRepository for Store {
    fn get_definition(
        &self,
        config_key: &str,
    ) -> RepoFuture<'_, Result<Option<ConfigDefinition>, ConfigError>> {
        self.repositories.configs.get_definition(config_key)
    }

    fn list_definitions(
        &self,
        filter: ConfigFilter,
    ) -> RepoFuture<'_, Result<Vec<ConfigDefinition>, ConfigError>> {
        self.repositories.configs.list_definitions(filter)
    }

    fn get_value(
        &self,
        config_key: &str,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> RepoFuture<'_, Result<Option<ConfigValue>, ConfigError>> {
        self.repositories
            .configs
            .get_value(config_key, scope_type, scope_id)
    }

    fn list_values(
        &self,
        config_key: &str,
    ) -> RepoFuture<'_, Result<Vec<ConfigValue>, ConfigError>> {
        self.repositories.configs.list_values(config_key)
    }

    fn set_value(&self, write: ConfigWrite) -> RepoFuture<'_, Result<ConfigValue, ConfigError>> {
        self.repositories.configs.set_value(write)
    }

    fn delete_value(
        &self,
        config_key: &str,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> RepoFuture<'_, Result<bool, ConfigError>> {
        self.repositories
            .configs
            .delete_value(config_key, scope_type, scope_id)
    }

    fn history(
        &self,
        config_key: &str,
        limit: u32,
    ) -> RepoFuture<'_, Result<Vec<ConfigHistoryEntry>, ConfigError>> {
        self.repositories.configs.history(config_key, limit)
    }
}
