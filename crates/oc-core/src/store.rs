//! SQLite 单写者存储与基于 actor 的串行写入边界。
//!
//! `Store` 只持有命令通道，真正的 `rusqlite::Connection` 被移动到专用线程，
//! 所有读写都在该线程串行执行。这样可以确保事件序号分配、controller 租约
//! 迁移与业务写入位于同一事务中，避免多连接竞争导致的顺序错乱。

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oc_protocol::{
    ControllerClaimResult, ControllerMutationResult, CreateSessionParams, Event, EventKind,
    ListEventsResult, Project, Session, SessionController, WorktreeRef,
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use tokio::sync::{mpsc, oneshot};

use crate::constants::{event_kind, event_payload};

const STORE_ACTOR_THREAD_NAME: &str = "opencreative-store";
const STORE_ACTOR_QUEUE_CAPACITY: usize = 64;
const SQLITE_BUSY_TIMEOUT_MS: u64 = 5_000;
const MIGRATION_VERSION_V1: i64 = 1;

/// 初始化数据库 schema 的首次迁移。
///
/// 迁移只允许向前追加；已发布迁移内容不得修改。该 SQL 同时创建 v1 全部
/// 核心表，即使部分表尚未被 RPC 使用，也作为后续兼容边界固定下来。
const MIGRATION_V1: &str = r#"
CREATE TABLE projects (
    id TEXT PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL
);

CREATE TABLE sessions (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id),
    title TEXT NOT NULL,
    cwd TEXT NOT NULL,
    controller_client_id TEXT,
    controller_lease_epoch INTEGER NOT NULL DEFAULT 0 CHECK (controller_lease_epoch >= 0),
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE TABLE worktrees (
    session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    branch TEXT NOT NULL,
    base_branch TEXT NOT NULL,
    path TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL
);

CREATE TABLE events (
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    seq INTEGER NOT NULL CHECK (seq > 0),
    kind TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    PRIMARY KEY (session_id, seq)
);

CREATE TABLE messages (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    parent_id TEXT,
    role TEXT NOT NULL,
    content_json TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL
);

CREATE TABLE tool_calls (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    run_id TEXT NOT NULL,
    name TEXT NOT NULL,
    arguments_json TEXT NOT NULL,
    status TEXT NOT NULL,
    ticket_id TEXT,
    created_at_ms INTEGER NOT NULL
);

CREATE TABLE approvals (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    tool_call_id TEXT NOT NULL,
    risk TEXT NOT NULL,
    summary TEXT NOT NULL,
    expires_at_ms INTEGER,
    decision TEXT,
    created_at_ms INTEGER NOT NULL
);

CREATE TABLE compactions (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    summary TEXT NOT NULL,
    first_kept_message_id TEXT,
    tokens_before INTEGER NOT NULL,
    system_snapshot_json TEXT,
    created_at_ms INTEGER NOT NULL
);

CREATE TABLE provider_configs (
    id TEXT PRIMARY KEY,
    provider TEXT NOT NULL,
    protocol TEXT NOT NULL,
    base_url TEXT,
    credential_ref TEXT,
    config_json TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL
);
"#;

const MIGRATIONS: &[(i64, &str)] = &[(MIGRATION_VERSION_V1, MIGRATION_V1)];

const PROJECT_SELECT: &str = "SELECT id, path, name, created_at_ms FROM projects";
const SESSION_SELECT: &str = r#"
SELECT
    s.id,
    s.project_id,
    s.title,
    s.cwd,
    s.controller_client_id,
    s.controller_lease_epoch,
    s.created_at_ms,
    s.updated_at_ms,
    w.branch,
    w.base_branch,
    w.path
FROM sessions s
LEFT JOIN worktrees w ON w.session_id = s.id
"#;

/// 存储 actor 的异步句柄，可被克隆并安全共享。
#[derive(Clone)]
pub struct Store {
    command_tx: mpsc::Sender<StoreCommand>,
}

impl Store {
    /// 打开或创建 SQLite 数据库并启动单写者 actor。
    ///
    /// 数据库父目录不存在时会自动创建；启动阶段执行 WAL、外键与迁移配置。
    pub async fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref();
        if path != Path::new(":memory:")
            && let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }

        let mut connection = Connection::open(path)?;
        configure_connection(&connection)?;
        run_migrations(&mut connection)?;

        let (command_tx, command_rx) = mpsc::channel(STORE_ACTOR_QUEUE_CAPACITY);
        // SQLite 连接由 actor 线程独占，调用线程只通过通道发送命令。
        std::thread::Builder::new()
            .name(STORE_ACTOR_THREAD_NAME.to_owned())
            .spawn(move || run_actor(connection, command_rx))?;

        Ok(Self { command_tx })
    }

    /// 打开仅用于测试或临时运行的内存数据库。
    pub async fn open_in_memory() -> Result<Self, StoreError> {
        Self::open(Path::new(":memory:")).await
    }

    /// 注册本地项目目录；路径不存在或不是目录时返回明确错误。
    pub async fn add_project(&self, path: String, name: String) -> Result<Project, StoreError> {
        self.send(move |reply| StoreCommand::AddProject { path, name, reply })
            .await
    }

    /// 返回全部已注册项目。
    pub async fn list_projects(&self) -> Result<Vec<Project>, StoreError> {
        self.send(|reply| StoreCommand::ListProjects { reply })
            .await
    }

    /// 创建会话并追加 `SessionCreated` 事件。
    pub async fn create_session(&self, params: CreateSessionParams) -> Result<Session, StoreError> {
        self.send(move |reply| StoreCommand::CreateSession { params, reply })
            .await
    }

    /// 按 ID 读取会话；不存在时返回 `None`。
    pub async fn get_session(&self, session_id: &str) -> Result<Option<Session>, StoreError> {
        let session_id = session_id.to_owned();
        self.send(move |reply| StoreCommand::GetSession { session_id, reply })
            .await
    }

    /// 返回全部会话。
    pub async fn list_sessions(&self) -> Result<Vec<Session>, StoreError> {
        self.send(|reply| StoreCommand::ListSessions { reply })
            .await
    }

    /// 申请会话的 active controller 租约。
    ///
    /// 租约空闲时签发新 epoch；同一客户端重复申请幂等；其他客户端
    /// 申请不改变状态并返回当前持有者。
    pub async fn claim_controller(
        &self,
        session_id: &str,
        client_id: &str,
    ) -> Result<ControllerClaimResult, StoreError> {
        let session_id = session_id.to_owned();
        let client_id = client_id.to_owned();
        self.send(move |reply| StoreCommand::ClaimController {
            session_id,
            client_id,
            reply,
        })
        .await
    }

    /// 释放与客户端和 epoch 精确匹配的 controller 租约。
    pub async fn release_controller(
        &self,
        session_id: &str,
        client_id: &str,
        lease_epoch: u64,
    ) -> Result<ControllerMutationResult, StoreError> {
        let session_id = session_id.to_owned();
        let client_id = client_id.to_owned();
        self.send(move |reply| StoreCommand::ReleaseController {
            session_id,
            client_id,
            lease_epoch,
            reply,
        })
        .await
    }

    /// 将 controller 租约从当前持有者移交给另一客户端。
    pub async fn transfer_controller(
        &self,
        session_id: &str,
        from_client_id: &str,
        to_client_id: &str,
        lease_epoch: u64,
    ) -> Result<ControllerMutationResult, StoreError> {
        let session_id = session_id.to_owned();
        let from_client_id = from_client_id.to_owned();
        let to_client_id = to_client_id.to_owned();
        self.send(move |reply| StoreCommand::TransferController {
            session_id,
            from_client_id,
            to_client_id,
            lease_epoch,
            reply,
        })
        .await
    }

    /// 读取会话中 `seq > after_seq` 的事件，最多返回 `limit` 条。
    pub async fn list_events(
        &self,
        session_id: &str,
        after_seq: u64,
        limit: u32,
    ) -> Result<ListEventsResult, StoreError> {
        let session_id = session_id.to_owned();
        self.send(move |reply| StoreCommand::ListEvents {
            session_id,
            after_seq,
            limit,
            reply,
        })
        .await
    }

    /// 返回已持久化会话数量，用于 `runtime.health`。
    pub async fn session_count(&self) -> Result<u64, StoreError> {
        self.send(|reply| StoreCommand::CountSessions { reply })
            .await
    }

    async fn send<T>(
        &self,
        make_command: impl FnOnce(Reply<T>) -> StoreCommand,
    ) -> Result<T, StoreError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.command_tx
            .send(make_command(reply_tx))
            .await
            .map_err(|_| StoreError::ActorUnavailable)?;
        reply_rx.await.map_err(|_| StoreError::ActorUnavailable)?
    }
}

type Reply<T> = oneshot::Sender<Result<T, StoreError>>;

enum StoreCommand {
    AddProject {
        path: String,
        name: String,
        reply: Reply<Project>,
    },
    ListProjects {
        reply: Reply<Vec<Project>>,
    },
    CreateSession {
        params: CreateSessionParams,
        reply: Reply<Session>,
    },
    GetSession {
        session_id: String,
        reply: Reply<Option<Session>>,
    },
    ListSessions {
        reply: Reply<Vec<Session>>,
    },
    ClaimController {
        session_id: String,
        client_id: String,
        reply: Reply<ControllerClaimResult>,
    },
    ReleaseController {
        session_id: String,
        client_id: String,
        lease_epoch: u64,
        reply: Reply<ControllerMutationResult>,
    },
    TransferController {
        session_id: String,
        from_client_id: String,
        to_client_id: String,
        lease_epoch: u64,
        reply: Reply<ControllerMutationResult>,
    },
    ListEvents {
        session_id: String,
        after_seq: u64,
        limit: u32,
        reply: Reply<ListEventsResult>,
    },
    CountSessions {
        reply: Reply<u64>,
    },
}

/// 存储层错误；错误消息不得包含凭据或完整事件载荷。
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// SQLite 执行或约束错误。
    #[error("数据库错误：{0}")]
    Database(#[from] rusqlite::Error),
    /// JSON 序列化或反序列化错误。
    #[error("JSON 序列化错误：{0}")]
    Json(#[from] serde_json::Error),
    /// 文件系统或存储线程启动失败。
    #[error("存储 I/O 错误：{0}")]
    Io(#[from] std::io::Error),
    /// actor 通道已关闭。
    #[error("存储 actor 不可用")]
    ActorUnavailable,
    /// 项目路径不存在。
    #[error("项目路径不存在：{0}")]
    ProjectPathNotFound(String),
    /// 项目路径存在但不是目录。
    #[error("项目路径不是目录：{0}")]
    ProjectPathNotDirectory(String),
    /// 项目 ID 不存在。
    #[error("项目不存在：{0}")]
    ProjectNotFound(String),
    /// 会话 ID 不存在。
    #[error("会话不存在：{0}")]
    SessionNotFound(String),
    /// controller 移交参数无效。
    #[error("controller 移交无效：{0}")]
    InvalidControllerTransfer(&'static str),
}

fn configure_connection(connection: &Connection) -> Result<(), StoreError> {
    connection.busy_timeout(Duration::from_millis(SQLITE_BUSY_TIMEOUT_MS))?;
    connection.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;",
    )?;
    Ok(())
}

fn run_migrations(connection: &mut Connection) -> Result<(), StoreError> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            applied_at_ms INTEGER NOT NULL
        );",
    )?;

    for (version, sql) in MIGRATIONS {
        let already_applied: Option<i64> = connection
            .query_row(
                "SELECT version FROM schema_migrations WHERE version = ?1",
                params![version],
                |row| row.get(0),
            )
            .optional()?;
        if already_applied.is_some() {
            continue;
        }

        // 每个迁移与版本记录在同一事务内提交，避免出现半迁移状态。
        let transaction = connection.transaction()?;
        transaction.execute_batch(sql)?;
        transaction.execute(
            "INSERT INTO schema_migrations (version, applied_at_ms) VALUES (?1, ?2)",
            params![version, to_i64(now_ms())],
        )?;
        transaction.commit()?;
    }
    Ok(())
}

fn run_actor(mut connection: Connection, mut command_rx: mpsc::Receiver<StoreCommand>) {
    while let Some(command) = command_rx.blocking_recv() {
        dispatch_command(&mut connection, command);
    }
}

fn dispatch_command(connection: &mut Connection, command: StoreCommand) {
    match command {
        StoreCommand::AddProject { path, name, reply } => {
            let _ = reply.send(add_project(connection, path, name));
        }
        StoreCommand::ListProjects { reply } => {
            let _ = reply.send(list_projects(connection));
        }
        StoreCommand::CreateSession { params, reply } => {
            let _ = reply.send(create_session(connection, params));
        }
        StoreCommand::GetSession { session_id, reply } => {
            let _ = reply.send(get_session(connection, &session_id));
        }
        StoreCommand::ListSessions { reply } => {
            let _ = reply.send(list_sessions(connection));
        }
        StoreCommand::ClaimController {
            session_id,
            client_id,
            reply,
        } => {
            let _ = reply.send(claim_controller(connection, &session_id, &client_id));
        }
        StoreCommand::ReleaseController {
            session_id,
            client_id,
            lease_epoch,
            reply,
        } => {
            let _ = reply.send(release_controller(
                connection,
                &session_id,
                &client_id,
                lease_epoch,
            ));
        }
        StoreCommand::TransferController {
            session_id,
            from_client_id,
            to_client_id,
            lease_epoch,
            reply,
        } => {
            let _ = reply.send(transfer_controller(
                connection,
                &session_id,
                &from_client_id,
                &to_client_id,
                lease_epoch,
            ));
        }
        StoreCommand::ListEvents {
            session_id,
            after_seq,
            limit,
            reply,
        } => {
            let _ = reply.send(list_events(connection, &session_id, after_seq, limit));
        }
        StoreCommand::CountSessions { reply } => {
            let _ = reply.send(session_count(connection));
        }
    }
}

fn add_project(
    connection: &mut Connection,
    path: String,
    name: String,
) -> Result<Project, StoreError> {
    let canonical =
        std::fs::canonicalize(&path).map_err(|_| StoreError::ProjectPathNotFound(path.clone()))?;
    if !canonical.is_dir() {
        return Err(StoreError::ProjectPathNotDirectory(path));
    }
    let canonical_path = canonical.to_string_lossy().into_owned();

    let transaction = connection.transaction()?;
    let existing = transaction
        .query_row(
            &format!("{PROJECT_SELECT} WHERE path = ?1"),
            params![canonical_path],
            project_from_row,
        )
        .optional()?;
    if let Some(project) = existing {
        transaction.commit()?;
        return Ok(project);
    }

    let project = Project {
        id: new_id(),
        path: canonical_path,
        name,
        created_at_ms: now_ms(),
    };
    transaction.execute(
        "INSERT INTO projects (id, path, name, created_at_ms) VALUES (?1, ?2, ?3, ?4)",
        params![
            project.id,
            project.path,
            project.name,
            to_i64(project.created_at_ms)
        ],
    )?;
    transaction.commit()?;
    Ok(project)
}

fn list_projects(connection: &Connection) -> Result<Vec<Project>, StoreError> {
    let mut statement =
        connection.prepare(&format!("{PROJECT_SELECT} ORDER BY created_at_ms, id"))?;
    let rows = statement.query_map([], project_from_row)?;
    let mut projects = Vec::new();
    for row in rows {
        projects.push(row?);
    }
    Ok(projects)
}

fn create_session(
    connection: &mut Connection,
    params: CreateSessionParams,
) -> Result<Session, StoreError> {
    let transaction = connection.transaction()?;
    let project = transaction
        .query_row(
            &format!("{PROJECT_SELECT} WHERE id = ?1"),
            params![params.project_id],
            project_from_row,
        )
        .optional()?
        .ok_or_else(|| StoreError::ProjectNotFound(params.project_id.clone()))?;

    let session_id = new_id();
    let now = now_ms();
    // 创建会话时一次性固定 cwd：worktree 路径优先，其次显式 cwd，最后项目根目录。
    let cwd = match &params.worktree {
        Some(worktree) => worktree.path.clone(),
        None => params.cwd.clone().unwrap_or_else(|| project.path.clone()),
    };

    transaction.execute(
        "INSERT INTO sessions (
            id, project_id, title, cwd, controller_client_id, controller_lease_epoch,
            created_at_ms, updated_at_ms
         ) VALUES (?1, ?2, ?3, ?4, NULL, 0, ?5, ?6)",
        params![
            session_id,
            params.project_id,
            params.title,
            cwd,
            to_i64(now),
            to_i64(now)
        ],
    )?;

    if let Some(worktree) = &params.worktree {
        transaction.execute(
            "INSERT INTO worktrees (session_id, branch, base_branch, path, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                session_id,
                worktree.branch,
                worktree.base_branch,
                worktree.path,
                to_i64(now)
            ],
        )?;
    }

    let mut payload = serde_json::Map::new();
    payload.insert(
        event_payload::TITLE.to_owned(),
        serde_json::Value::String(params.title.clone()),
    );
    payload.insert(
        event_payload::CWD.to_owned(),
        serde_json::Value::String(cwd.clone()),
    );
    append_event(
        &transaction,
        &session_id,
        EventKind::SessionCreated,
        serde_json::Value::Object(payload),
        now,
    )?;
    transaction.commit()?;

    Ok(Session {
        id: session_id,
        project_id: params.project_id,
        title: params.title,
        cwd,
        worktree: params.worktree,
        controller: None,
        created_at_ms: now,
        updated_at_ms: now,
    })
}

fn get_session(connection: &Connection, session_id: &str) -> Result<Option<Session>, StoreError> {
    let session = connection
        .query_row(
            &format!("{SESSION_SELECT} WHERE s.id = ?1"),
            params![session_id],
            session_from_row,
        )
        .optional()?;
    Ok(session)
}

fn list_sessions(connection: &Connection) -> Result<Vec<Session>, StoreError> {
    let mut statement =
        connection.prepare(&format!("{SESSION_SELECT} ORDER BY s.created_at_ms, s.id"))?;
    let rows = statement.query_map([], session_from_row)?;
    let mut sessions = Vec::new();
    for row in rows {
        sessions.push(row?);
    }
    Ok(sessions)
}

fn claim_controller(
    connection: &mut Connection,
    session_id: &str,
    client_id: &str,
) -> Result<ControllerClaimResult, StoreError> {
    let transaction = connection.transaction()?;
    let (current_client_id, current_epoch) = read_controller_state(&transaction, session_id)?;
    let current = current_client_id.map(|client_id| SessionController {
        client_id,
        lease_epoch: current_epoch,
    });

    if let Some(controller) = current.clone() {
        transaction.commit()?;
        let leased = controller.client_id == client_id;
        return Ok(ControllerClaimResult {
            leased,
            controller: Some(controller),
        });
    }

    // epoch 在 controller 空闲期间仍然保留，下一次认领必须继续递增，
    // 防止旧连接持有的已过期 epoch 在重新认领后重新生效。
    let next_epoch = current_epoch.saturating_add(1);
    let now = now_ms();
    transaction.execute(
        "UPDATE sessions
         SET controller_client_id = ?1, controller_lease_epoch = ?2, updated_at_ms = ?3
         WHERE id = ?4",
        params![client_id, to_i64(next_epoch), to_i64(now), session_id],
    )?;
    let controller = SessionController {
        client_id: client_id.to_owned(),
        lease_epoch: next_epoch,
    };
    append_event(
        &transaction,
        session_id,
        EventKind::ControllerClaimed,
        controller_payload(client_id, next_epoch),
        now,
    )?;
    transaction.commit()?;

    Ok(ControllerClaimResult {
        leased: true,
        controller: Some(controller),
    })
}

fn release_controller(
    connection: &mut Connection,
    session_id: &str,
    client_id: &str,
    lease_epoch: u64,
) -> Result<ControllerMutationResult, StoreError> {
    let transaction = connection.transaction()?;
    let current = read_current_controller(&transaction, session_id)?;

    let matches = current.as_ref().is_some_and(|controller| {
        controller.client_id == client_id && controller.lease_epoch == lease_epoch
    });
    if !matches {
        transaction.commit()?;
        return Ok(ControllerMutationResult {
            applied: false,
            controller: current,
        });
    }

    let now = now_ms();
    transaction.execute(
        "UPDATE sessions SET controller_client_id = NULL, updated_at_ms = ?1 WHERE id = ?2",
        params![to_i64(now), session_id],
    )?;
    append_event(
        &transaction,
        session_id,
        EventKind::ControllerReleased,
        controller_payload(client_id, lease_epoch),
        now,
    )?;
    transaction.commit()?;
    Ok(ControllerMutationResult {
        applied: true,
        controller: None,
    })
}

fn transfer_controller(
    connection: &mut Connection,
    session_id: &str,
    from_client_id: &str,
    to_client_id: &str,
    lease_epoch: u64,
) -> Result<ControllerMutationResult, StoreError> {
    if to_client_id.trim().is_empty() || to_client_id == from_client_id {
        return Err(StoreError::InvalidControllerTransfer(
            "目标客户端不能为空且不能与当前 controller 相同",
        ));
    }

    let transaction = connection.transaction()?;
    let current = read_current_controller(&transaction, session_id)?;
    let matches = current.as_ref().is_some_and(|controller| {
        controller.client_id == from_client_id && controller.lease_epoch == lease_epoch
    });
    if !matches {
        transaction.commit()?;
        return Ok(ControllerMutationResult {
            applied: false,
            controller: current,
        });
    }

    let next_epoch = lease_epoch.saturating_add(1);
    let now = now_ms();
    transaction.execute(
        "UPDATE sessions
         SET controller_client_id = ?1, controller_lease_epoch = ?2, updated_at_ms = ?3
         WHERE id = ?4",
        params![to_client_id, to_i64(next_epoch), to_i64(now), session_id],
    )?;
    let controller = SessionController {
        client_id: to_client_id.to_owned(),
        lease_epoch: next_epoch,
    };
    let mut payload = serde_json::Map::new();
    payload.insert(
        event_payload::FROM_CLIENT_ID.to_owned(),
        serde_json::Value::String(from_client_id.to_owned()),
    );
    payload.insert(
        event_payload::TO_CLIENT_ID.to_owned(),
        serde_json::Value::String(to_client_id.to_owned()),
    );
    payload.insert(
        event_payload::LEASE_EPOCH.to_owned(),
        serde_json::Value::from(next_epoch),
    );
    append_event(
        &transaction,
        session_id,
        EventKind::ControllerTransferred,
        serde_json::Value::Object(payload),
        now,
    )?;
    transaction.commit()?;

    Ok(ControllerMutationResult {
        applied: true,
        controller: Some(controller),
    })
}

fn list_events(
    connection: &Connection,
    session_id: &str,
    after_seq: u64,
    limit: u32,
) -> Result<ListEventsResult, StoreError> {
    let exists: Option<i64> = connection
        .query_row(
            "SELECT 1 FROM sessions WHERE id = ?1",
            params![session_id],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Err(StoreError::SessionNotFound(session_id.to_owned()));
    }

    let page_size = limit.max(1);
    let mut statement = connection.prepare(
        "SELECT seq, session_id, kind, payload_json, created_at_ms
         FROM events
         WHERE session_id = ?1 AND seq > ?2
         ORDER BY seq ASC
         LIMIT ?3",
    )?;
    let rows = statement.query_map(
        params![session_id, to_i64(after_seq), i64::from(page_size)],
        event_from_row,
    )?;

    let mut events = Vec::new();
    for row in rows {
        events.push(row?);
    }
    let next_after_seq = events.last().map_or(after_seq, |event| event.seq);
    Ok(ListEventsResult {
        events,
        next_after_seq,
        requires_snapshot: false,
    })
}

fn session_count(connection: &Connection) -> Result<u64, StoreError> {
    let count: i64 = connection.query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0))?;
    Ok(u64::try_from(count).unwrap_or(0))
}

fn read_current_controller(
    transaction: &Transaction<'_>,
    session_id: &str,
) -> Result<Option<SessionController>, StoreError> {
    let (client_id, lease_epoch) = read_controller_state(transaction, session_id)?;
    Ok(client_id.map(|client_id| SessionController {
        client_id,
        lease_epoch,
    }))
}

fn read_controller_state(
    transaction: &Transaction<'_>,
    session_id: &str,
) -> Result<(Option<String>, u64), StoreError> {
    let row: Option<(Option<String>, i64)> = transaction
        .query_row(
            "SELECT controller_client_id, controller_lease_epoch
             FROM sessions
             WHERE id = ?1",
            params![session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let (client_id, lease_epoch) =
        row.ok_or_else(|| StoreError::SessionNotFound(session_id.to_owned()))?;
    Ok((client_id, from_i64(lease_epoch)))
}

fn append_event(
    transaction: &Transaction<'_>,
    session_id: &str,
    kind: EventKind,
    payload: serde_json::Value,
    created_at_ms: u64,
) -> Result<u64, StoreError> {
    // 单写者 actor 保证同一事务内读到的 MAX(seq) 不会被其他写者推进，
    // 从而在数据库约束之外仍保持会话事件序号严格连续。
    let next_seq: i64 = transaction.query_row(
        "SELECT COALESCE(MAX(seq), 0) + 1 FROM events WHERE session_id = ?1",
        params![session_id],
        |row| row.get(0),
    )?;
    let payload_json = serde_json::to_string(&payload)?;
    transaction.execute(
        "INSERT INTO events (session_id, seq, kind, payload_json, created_at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            session_id,
            next_seq,
            event_kind_to_str(kind),
            payload_json,
            to_i64(created_at_ms)
        ],
    )?;
    Ok(from_i64(next_seq))
}

fn controller_payload(client_id: &str, lease_epoch: u64) -> serde_json::Value {
    let mut payload = serde_json::Map::new();
    payload.insert(
        event_payload::CLIENT_ID.to_owned(),
        serde_json::Value::String(client_id.to_owned()),
    );
    payload.insert(
        event_payload::LEASE_EPOCH.to_owned(),
        serde_json::Value::from(lease_epoch),
    );
    serde_json::Value::Object(payload)
}

fn project_from_row(row: &Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project {
        id: row.get(0)?,
        path: row.get(1)?,
        name: row.get(2)?,
        created_at_ms: from_i64(row.get::<_, i64>(3)?),
    })
}

fn session_from_row(row: &Row<'_>) -> rusqlite::Result<Session> {
    let controller_client_id: Option<String> = row.get(4)?;
    let lease_epoch = from_i64(row.get::<_, i64>(5)?);
    let controller = controller_client_id.map(|client_id| SessionController {
        client_id,
        lease_epoch,
    });
    let branch: Option<String> = row.get(8)?;
    let base_branch: Option<String> = row.get(9)?;
    let path: Option<String> = row.get(10)?;
    let worktree = match (branch, base_branch, path) {
        (Some(branch), Some(base_branch), Some(path)) => Some(WorktreeRef {
            branch,
            base_branch,
            path,
        }),
        _ => None,
    };
    Ok(Session {
        id: row.get(0)?,
        project_id: row.get(1)?,
        title: row.get(2)?,
        cwd: row.get(3)?,
        worktree,
        controller,
        created_at_ms: from_i64(row.get::<_, i64>(6)?),
        updated_at_ms: from_i64(row.get::<_, i64>(7)?),
    })
}

fn event_from_row(row: &Row<'_>) -> rusqlite::Result<Event> {
    let kind: String = row.get(2)?;
    let payload_json: String = row.get(3)?;
    let payload = serde_json::from_str(&payload_json).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(error))
    })?;
    let kind = parse_event_kind(&kind).ok_or_else(|| {
        let error = std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("unknown event kind: {kind}"),
        );
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(error))
    })?;
    Ok(Event {
        seq: from_i64(row.get::<_, i64>(0)?),
        session_id: row.get(1)?,
        kind,
        payload,
        created_at_ms: from_i64(row.get::<_, i64>(4)?),
    })
}

fn event_kind_to_str(kind: EventKind) -> &'static str {
    match kind {
        EventKind::SessionCreated => event_kind::SESSION_CREATED,
        EventKind::ControllerClaimed => event_kind::CONTROLLER_CLAIMED,
        EventKind::ControllerReleased => event_kind::CONTROLLER_RELEASED,
        EventKind::ControllerTransferred => event_kind::CONTROLLER_TRANSFERRED,
    }
}

fn parse_event_kind(value: &str) -> Option<EventKind> {
    match value {
        event_kind::SESSION_CREATED => Some(EventKind::SessionCreated),
        event_kind::CONTROLLER_CLAIMED => Some(EventKind::ControllerClaimed),
        event_kind::CONTROLLER_RELEASED => Some(EventKind::ControllerReleased),
        event_kind::CONTROLLER_TRANSFERRED => Some(EventKind::ControllerTransferred),
        _ => None,
    }
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

fn to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn from_i64(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}
