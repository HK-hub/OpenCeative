//! SQLite 连接配置、迁移执行与仓储集合装配。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sea_orm::sqlx::sqlite::SqliteJournalMode;
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseBackend, DatabaseConnection, Statement,
};

use crate::domain::error::StoreError;
use crate::domain::repositories::{
    ApprovalRepository, BackgroundTaskRepository, CompactionRepository, ConfigRepository,
    ControllerLeaseRepository, CronRepository, EventRepository, EventTriggerRepository,
    GoalRepository, MessageRepository, ModelCallRepository, OutboxRepository, ProjectRepository,
    QuestionRepository, Repositories, RunSnapshotRepository, RuntimeLeaseRepository,
    SessionCheckpointRepository, SessionInboxRepository, SessionLogRepository, SessionRepository,
    SessionRunnerRepository, SessionSummaryRepository, SessionTodoRepository, SpillRepository,
    TeamRepository, TeamRequestRepository, UnitOfWorkFactory, WorktreeRepository,
};

use super::connection::SqliteConn;
use super::projections::SqliteSessionSummaryProjection;
use super::repositories::{
    SqliteApprovalRepository, SqliteBackgroundTaskRepository, SqliteCompactionRepository,
    SqliteConfigRepository, SqliteControllerLeaseRepository, SqliteCronRepository,
    SqliteEventRepository, SqliteEventTriggerRepository, SqliteGoalRepository,
    SqliteMemoryRetriever, SqliteMemoryStore, SqliteMessageRepository, SqliteModelCallRepository,
    SqliteOutboxRepository, SqliteProjectRepository, SqliteQuestionRepository,
    SqliteRunSnapshotRepository, SqliteRuntimeLeaseRepository, SqliteSessionCheckpointRepository,
    SqliteSessionInboxRepository, SqliteSessionLogRepository, SqliteSessionRepository,
    SqliteSessionRunnerRepository, SqliteSessionSummaryRepository, SqliteSessionTodoRepository,
    SqliteSpillRepository, SqliteTaskRepository, SqliteTeamRepository, SqliteTeamRequestRepository,
    SqliteWorktreeRepository,
};
use super::unit_of_work::SqliteUnitOfWorkFactory;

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

    /// 使用 SQLite `VACUUM INTO` 导出一致性备份；目标已存在时拒绝覆盖。
    pub async fn backup_to(&self, output: &Path) -> Result<(), StoreError> {
        if output.exists() {
            return Err(StoreError::InvalidData(format!(
                "备份目标已存在：{}",
                output.display()
            )));
        }
        if let Some(parent) = output.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let target = output.to_string_lossy().into_owned();
        let statement = Statement::from_sql_and_values(
            DatabaseBackend::Sqlite,
            "VACUUM INTO ?",
            [target.into()],
        );
        self.connection
            .execute_raw(statement)
            .await
            .map_err(|error| StoreError::Database(error.to_string()))?;
        Ok(())
    }

    /// 构造一组绑定到本数据库的仓储实现。
    pub fn repositories(&self) -> Repositories {
        let conn = SqliteConn::pool(self.connection.clone());
        let unit_of_work: Arc<dyn UnitOfWorkFactory> =
            Arc::new(SqliteUnitOfWorkFactory::new(self.connection.clone()));
        build_repositories(conn, unit_of_work)
    }
}

/// 使用指定连接句柄装配仓储集合（池模式或事务单元模式）。
pub(crate) fn build_repositories(
    conn: SqliteConn,
    unit_of_work: Arc<dyn UnitOfWorkFactory>,
) -> Repositories {
    let activity = build_activity_repositories(&conn);
    Repositories {
        projects: Arc::new(SqliteProjectRepository::new(conn.clone()))
            as Arc<dyn ProjectRepository>,
        sessions: Arc::new(SqliteSessionRepository::new(conn.clone()))
            as Arc<dyn SessionRepository>,
        controllers: Arc::new(SqliteControllerLeaseRepository::new(conn.clone()))
            as Arc<dyn ControllerLeaseRepository>,
        messages: Arc::new(SqliteMessageRepository::new(conn.clone()))
            as Arc<dyn MessageRepository>,
        session_log: Arc::new(SqliteSessionLogRepository::new(conn.clone()))
            as Arc<dyn SessionLogRepository>,
        events: Arc::new(SqliteEventRepository::new(conn.clone())) as Arc<dyn EventRepository>,
        compactions: Arc::new(SqliteCompactionRepository::new(conn.clone()))
            as Arc<dyn CompactionRepository>,
        configs: Arc::new(SqliteConfigRepository::new(conn.clone())) as Arc<dyn ConfigRepository>,
        run_snapshots: Arc::new(SqliteRunSnapshotRepository::new(conn.clone()))
            as Arc<dyn RunSnapshotRepository>,
        spills: Arc::new(SqliteSpillRepository::new(conn.clone())) as Arc<dyn SpillRepository>,
        outbox: Arc::new(SqliteOutboxRepository::new(conn.clone())) as Arc<dyn OutboxRepository>,
        memories: Arc::new(SqliteMemoryStore::new(conn.clone())),
        memory_retriever: Arc::new(SqliteMemoryRetriever::new(conn.clone())),
        tasks: Arc::new(SqliteTaskRepository::new(conn.clone())),
        todos: Arc::new(SqliteSessionTodoRepository::new(conn.clone()))
            as Arc<dyn SessionTodoRepository>,
        goals: Arc::new(SqliteGoalRepository::new(conn.clone())) as Arc<dyn GoalRepository>,
        background_tasks: Arc::new(SqliteBackgroundTaskRepository::new(conn.clone()))
            as Arc<dyn BackgroundTaskRepository>,
        cron: Arc::new(SqliteCronRepository::new(conn.clone())) as Arc<dyn CronRepository>,
        team: Arc::new(SqliteTeamRepository::new(conn.clone())) as Arc<dyn TeamRepository>,
        team_requests: Arc::new(SqliteTeamRequestRepository::new(conn.clone()))
            as Arc<dyn TeamRequestRepository>,
        worktrees: Arc::new(SqliteWorktreeRepository::new(conn.clone()))
            as Arc<dyn WorktreeRepository>,
        approvals: Arc::new(SqliteApprovalRepository::new(conn.clone()))
            as Arc<dyn ApprovalRepository>,
        questions: Arc::new(SqliteQuestionRepository::new(conn.clone()))
            as Arc<dyn QuestionRepository>,
        model_calls: Arc::new(SqliteModelCallRepository::new(conn.clone()))
            as Arc<dyn ModelCallRepository>,
        unit_of_work,
        session_summaries: activity.session_summaries,
        session_summary_projection: activity.session_summary_projection,
        runtime_leases: activity.runtime_leases,
        inbox: activity.inbox,
        checkpoints: activity.checkpoints,
        session_runner: Arc::new(SqliteSessionRunnerRepository::new(conn.clone()))
            as Arc<dyn SessionRunnerRepository>,
        event_triggers: Arc::new(SqliteEventTriggerRepository::new(conn.clone()))
            as Arc<dyn EventTriggerRepository>,
    }
}

struct ActivityRepositories {
    session_summaries: Arc<dyn SessionSummaryRepository>,
    session_summary_projection: Arc<dyn crate::domain::repositories::Projection>,
    runtime_leases: Arc<dyn RuntimeLeaseRepository>,
    inbox: Arc<dyn SessionInboxRepository>,
    checkpoints: Arc<dyn SessionCheckpointRepository>,
}

fn build_activity_repositories(conn: &SqliteConn) -> ActivityRepositories {
    ActivityRepositories {
        session_summaries: Arc::new(SqliteSessionSummaryRepository::new(conn.clone()))
            as Arc<dyn SessionSummaryRepository>,
        session_summary_projection: Arc::new(SqliteSessionSummaryProjection::new(conn.clone()))
            as Arc<dyn crate::domain::repositories::Projection>,
        runtime_leases: Arc::new(SqliteRuntimeLeaseRepository::new(conn.clone()))
            as Arc<dyn RuntimeLeaseRepository>,
        inbox: Arc::new(SqliteSessionInboxRepository::new(conn.clone()))
            as Arc<dyn SessionInboxRepository>,
        checkpoints: Arc::new(SqliteSessionCheckpointRepository::new(conn.clone()))
            as Arc<dyn SessionCheckpointRepository>,
    }
}
