//! SQLite 连接配置、迁移执行与仓储集合装配。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sea_orm::sqlx::sqlite::SqliteJournalMode;
use sea_orm::{ConnectOptions, Database, DatabaseConnection};

use crate::domain::error::StoreError;
use crate::domain::repositories::{
    ApprovalRepository, BackgroundTaskRepository, CompactionRepository, ConfigRepository,
    ControllerLeaseRepository, CronRepository, EventRepository, MessageRepository,
    ModelCallRepository, OutboxRepository, ProjectRepository, Repositories, RunSnapshotRepository,
    SessionRepository, SpillRepository, TeamRepository, TeamRequestRepository, WorktreeRepository,
};

use super::repositories::{
    SqliteApprovalRepository, SqliteBackgroundTaskRepository, SqliteCompactionRepository,
    SqliteConfigRepository, SqliteControllerLeaseRepository, SqliteCronRepository,
    SqliteEventRepository, SqliteMemoryRetriever, SqliteMemoryStore, SqliteMessageRepository,
    SqliteModelCallRepository, SqliteOutboxRepository, SqliteProjectRepository,
    SqliteRunSnapshotRepository, SqliteSessionRepository, SqliteSpillRepository,
    SqliteTaskRepository, SqliteTeamRepository, SqliteTeamRequestRepository,
    SqliteWorktreeRepository,
};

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
    pub async fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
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
        super::migrations::run_migrations(&connection).await?;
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
    let model_call_connection = connection.clone();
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
        memories: Arc::new(SqliteMemoryStore::new(connection.clone())),
        memory_retriever: Arc::new(SqliteMemoryRetriever::new(connection.clone())),
        tasks: Arc::new(SqliteTaskRepository::new(connection.clone())),
        background_tasks: Arc::new(SqliteBackgroundTaskRepository::new(connection.clone()))
            as Arc<dyn BackgroundTaskRepository>,
        cron: Arc::new(SqliteCronRepository::new(connection.clone())) as Arc<dyn CronRepository>,
        team: Arc::new(SqliteTeamRepository::new(connection.clone())) as Arc<dyn TeamRepository>,
        team_requests: Arc::new(SqliteTeamRequestRepository::new(connection.clone()))
            as Arc<dyn TeamRequestRepository>,
        worktrees: Arc::new(SqliteWorktreeRepository::new(connection.clone()))
            as Arc<dyn WorktreeRepository>,
        approvals: Arc::new(SqliteApprovalRepository::new(connection))
            as Arc<dyn ApprovalRepository>,
        model_calls: Arc::new(SqliteModelCallRepository::new(model_call_connection))
            as Arc<dyn ModelCallRepository>,
    }
}
