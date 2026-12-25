//! SQLite 单写者存储与基于 actor 的串行写入边界。
//!
//! `Store` 只持有命令通道，真正的 `rusqlite::Connection` 被移动到专用线程，
//! 所有读写都在该线程串行执行。这样可以确保事件序号分配、controller 租约
//! 迁移与业务写入位于同一事务中，避免多连接竞争导致的顺序错乱。

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oc_protocol::{
    Compaction, ControllerClaimResult, ControllerMutationResult, CreateSessionParams, Event,
    EventKind, ListEventsResult, MessageNode, MessageRole, Project, Session, SessionController,
    ToolCallSpec, WorktreeRef,
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use tokio::sync::{mpsc, oneshot};

use crate::config_system::{
    ConfigDefinition, ConfigError, ConfigFilter, ConfigHistoryEntry, ConfigScopeType, ConfigValue,
    ConfigValueType, ConfigWrite, clamp_history_limit,
};
use crate::constants::{event_kind, event_payload, message_role};

const STORE_ACTOR_THREAD_NAME: &str = "opencreative-store";
const STORE_ACTOR_QUEUE_CAPACITY: usize = 64;
const SQLITE_BUSY_TIMEOUT_MS: u64 = 5_000;
const MIGRATION_VERSION_V1: i64 = 1;
const MIGRATION_VERSION_V2: i64 = 2;
const MIGRATION_VERSION_V3: i64 = 3;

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

const MIGRATION_V2: &str = r#"
ALTER TABLE messages ADD COLUMN tool_calls_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE messages ADD COLUMN tool_call_id TEXT;
"#;

/// 配置中心 v3：定义、作用域覆盖值、变更历史和种子配置项。
const MIGRATION_V3: &str = r#"
CREATE TABLE config_definitions (
    config_key TEXT PRIMARY KEY,
    category TEXT NOT NULL,
    tags_json TEXT NOT NULL,
    value_type TEXT NOT NULL,
    default_value_json TEXT NOT NULL,
    description TEXT NOT NULL,
    constraints_json TEXT NOT NULL DEFAULT '{}',
    is_secret_ref INTEGER NOT NULL DEFAULT 0 CHECK (is_secret_ref IN (0, 1)),
    is_editable INTEGER NOT NULL DEFAULT 1 CHECK (is_editable IN (0, 1)),
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE TABLE config_values (
    id TEXT PRIMARY KEY,
    config_key TEXT NOT NULL REFERENCES config_definitions(config_key) ON DELETE CASCADE,
    scope_type TEXT NOT NULL,
    scope_id TEXT NOT NULL DEFAULT '',
    value_json TEXT NOT NULL,
    version INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    UNIQUE (config_key, scope_type, scope_id)
);

CREATE INDEX idx_config_values_scope ON config_values(scope_type, scope_id);

CREATE TABLE config_history (
    id TEXT PRIMARY KEY,
    config_key TEXT NOT NULL,
    scope_type TEXT NOT NULL,
    scope_id TEXT NOT NULL DEFAULT '',
    old_value_json TEXT,
    new_value_json TEXT,
    actor TEXT NOT NULL,
    reason TEXT,
    created_at_ms INTEGER NOT NULL
);

CREATE INDEX idx_config_history_key ON config_history(config_key, created_at_ms DESC);

INSERT INTO config_definitions (
    config_key, category, tags_json, value_type, default_value_json, description,
    constraints_json, is_secret_ref, is_editable, created_at_ms, updated_at_ms
) VALUES
('execution.environment', 'execution', '["execution","sandbox","security"]', 'enum', '"native"',
 '执行环境：native 在真实本机环境执行；sandboxed 在受控沙箱环境执行',
 '{"allowed_values":["native","sandboxed"]}', 0, 1,
 CAST(strftime('%s','now') AS INTEGER) * 1000, CAST(strftime('%s','now') AS INTEGER) * 1000),
('execution.sandbox.filesystem', 'execution', '["sandbox","filesystem"]', 'enum', '"workspace_write"',
 '沙箱环境文件系统档位（仅 sandboxed 生效）',
 '{"allowed_values":["read_only","workspace_write","full_access"]}', 0, 1,
 CAST(strftime('%s','now') AS INTEGER) * 1000, CAST(strftime('%s','now') AS INTEGER) * 1000),
('harness.auto_compact', 'harness', '["context","compaction"]', 'boolean', 'true',
 '是否在模型上下文接近阈值时自动压缩', '{}', 0, 1,
 CAST(strftime('%s','now') AS INTEGER) * 1000, CAST(strftime('%s','now') AS INTEGER) * 1000),
('harness.context_window_tokens', 'harness', '["context","compaction"]', 'integer', '128000',
 '模型上下文窗口估算上限', '{"min":1024}', 0, 1,
 CAST(strftime('%s','now') AS INTEGER) * 1000, CAST(strftime('%s','now') AS INTEGER) * 1000),
('harness.reserve_tokens', 'harness', '["context","compaction"]', 'integer', '16000',
 '为模型输出预留的 token 预算', '{"min":0}', 0, 1,
 CAST(strftime('%s','now') AS INTEGER) * 1000, CAST(strftime('%s','now') AS INTEGER) * 1000),
('harness.keep_recent_tokens', 'harness', '["context","compaction"]', 'integer', '20000',
 '压缩时保留最近消息的 token 预算', '{"min":1}', 0, 1,
 CAST(strftime('%s','now') AS INTEGER) * 1000, CAST(strftime('%s','now') AS INTEGER) * 1000),
('harness.default_model', 'harness', '["provider","model"]', 'string', '"gpt-4o-mini"',
 '默认模型标识', '{}', 0, 1,
 CAST(strftime('%s','now') AS INTEGER) * 1000, CAST(strftime('%s','now') AS INTEGER) * 1000),
('tools.command_timeout_ms', 'tools', '["tools","timeout"]', 'duration_ms', '120000',
 '单条命令默认超时时间（毫秒）', '{"min":1}', 0, 1,
 CAST(strftime('%s','now') AS INTEGER) * 1000, CAST(strftime('%s','now') AS INTEGER) * 1000),
('tools.max_tool_output_chars', 'tools', '["tools","context"]', 'integer', '32768',
 '工具输出进入上下文前的最大字符数', '{"min":1}', 0, 1,
 CAST(strftime('%s','now') AS INTEGER) * 1000, CAST(strftime('%s','now') AS INTEGER) * 1000),
('provider.openai.api_key', 'provider', '["provider","credential"]', 'credential_ref', '""',
 'OpenAI 兼容端点 API Key 的凭据引用（禁止明文）', '{}', 1, 1,
 CAST(strftime('%s','now') AS INTEGER) * 1000, CAST(strftime('%s','now') AS INTEGER) * 1000);
"#;

const MIGRATIONS: &[(i64, &str)] = &[
    (MIGRATION_VERSION_V1, MIGRATION_V1),
    (MIGRATION_VERSION_V2, MIGRATION_V2),
    (MIGRATION_VERSION_V3, MIGRATION_V3),
];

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

const MESSAGE_SELECT: &str = r#"
SELECT id, session_id, parent_id, role, content_json, tool_calls_json, tool_call_id, created_at_ms
FROM messages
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

    /// 追加一条会话消息并返回持久化节点。
    ///
    /// 线性会话的 `parent_id` 自动指向同会话上一条消息；工具调用声明与
    /// 工具调用标识分别保存，保证重启后可重建模型上下文。
    pub async fn append_message(
        &self,
        session_id: &str,
        role: MessageRole,
        content: String,
        tool_calls: Vec<ToolCallSpec>,
        tool_call_id: Option<String>,
    ) -> Result<MessageNode, StoreError> {
        let session_id = session_id.to_owned();
        self.send(move |reply| StoreCommand::AppendMessage {
            session_id,
            role,
            content,
            tool_calls,
            tool_call_id,
            reply,
        })
        .await
    }

    /// 按写入顺序返回会话消息。
    pub async fn list_messages(&self, session_id: &str) -> Result<Vec<MessageNode>, StoreError> {
        let session_id = session_id.to_owned();
        self.send(move |reply| StoreCommand::ListMessages { session_id, reply })
            .await
    }

    /// 追加一条会话事件并返回带序号的事件。
    pub async fn append_event(
        &self,
        session_id: &str,
        kind: EventKind,
        payload: serde_json::Value,
    ) -> Result<Event, StoreError> {
        let session_id = session_id.to_owned();
        self.send(move |reply| StoreCommand::AppendEvent {
            session_id,
            kind,
            payload,
            reply,
        })
        .await
    }

    /// 校验客户端是否持有会话当前有效的 controller 租约。
    pub async fn validate_controller(
        &self,
        session_id: &str,
        client_id: &str,
        lease_epoch: u64,
    ) -> Result<bool, StoreError> {
        let session_id = session_id.to_owned();
        let client_id = client_id.to_owned();
        self.send(move |reply| StoreCommand::ValidateController {
            session_id,
            client_id,
            lease_epoch,
            reply,
        })
        .await
    }

    /// 追加一条上下文压缩记录，并同时写入 `context_compacted` 事件。
    pub async fn append_compaction(
        &self,
        session_id: &str,
        compaction: Compaction,
    ) -> Result<(), StoreError> {
        let session_id = session_id.to_owned();
        self.send(move |reply| StoreCommand::AppendCompaction {
            session_id,
            compaction,
            reply,
        })
        .await
    }

    /// 返回会话最新一次上下文压缩；没有压缩记录时返回 `None`。
    pub async fn latest_compaction(
        &self,
        session_id: &str,
    ) -> Result<Option<Compaction>, StoreError> {
        let session_id = session_id.to_owned();
        self.send(move |reply| StoreCommand::LatestCompaction { session_id, reply })
            .await
    }

    /// 读取配置定义。
    pub async fn config_get_definition(
        &self,
        config_key: String,
    ) -> Result<Option<ConfigDefinition>, ConfigError> {
        self.send_config(move |reply| StoreCommand::ConfigGetDefinition { config_key, reply })
            .await
    }

    /// 按分类/标签列出配置定义。
    pub async fn config_list_definitions(
        &self,
        filter: ConfigFilter,
    ) -> Result<Vec<ConfigDefinition>, ConfigError> {
        self.send_config(move |reply| StoreCommand::ConfigListDefinitions { filter, reply })
            .await
    }

    /// 读取某个作用域下的配置覆盖值。
    pub async fn config_get_value(
        &self,
        config_key: String,
        scope_type: ConfigScopeType,
        scope_id: String,
    ) -> Result<Option<ConfigValue>, ConfigError> {
        self.send_config(move |reply| StoreCommand::ConfigGetValue {
            config_key,
            scope_type,
            scope_id,
            reply,
        })
        .await
    }

    /// 列出某个配置键的全部作用域覆盖值。
    pub async fn config_list_values(
        &self,
        config_key: String,
    ) -> Result<Vec<ConfigValue>, ConfigError> {
        self.send_config(move |reply| StoreCommand::ConfigListValues { config_key, reply })
            .await
    }

    /// 写入配置覆盖值并记录历史。
    pub async fn config_set_value(&self, write: ConfigWrite) -> Result<ConfigValue, ConfigError> {
        self.send_config(move |reply| StoreCommand::ConfigSetValue { write, reply })
            .await
    }

    /// 删除配置覆盖值并记录历史。
    pub async fn config_delete_value(
        &self,
        config_key: String,
        scope_type: ConfigScopeType,
        scope_id: String,
    ) -> Result<bool, ConfigError> {
        self.send_config(move |reply| StoreCommand::ConfigDeleteValue {
            config_key,
            scope_type,
            scope_id,
            reply,
        })
        .await
    }

    /// 查询配置变更历史。
    pub async fn config_history(
        &self,
        config_key: String,
        limit: u32,
    ) -> Result<Vec<ConfigHistoryEntry>, ConfigError> {
        self.send_config(move |reply| StoreCommand::ConfigHistory {
            config_key,
            limit,
            reply,
        })
        .await
    }

    async fn send_config<T>(
        &self,
        make_command: impl FnOnce(ConfigReply<T>) -> StoreCommand,
    ) -> Result<T, ConfigError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.command_tx
            .send(make_command(reply_tx))
            .await
            .map_err(|_| ConfigError::Store("配置存储 actor 不可用".to_owned()))?;
        reply_rx
            .await
            .map_err(|_| ConfigError::Store("配置存储 actor 已关闭".to_owned()))?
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
type ConfigReply<T> = oneshot::Sender<Result<T, ConfigError>>;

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
    AppendMessage {
        session_id: String,
        role: MessageRole,
        content: String,
        tool_calls: Vec<ToolCallSpec>,
        tool_call_id: Option<String>,
        reply: Reply<MessageNode>,
    },
    ListMessages {
        session_id: String,
        reply: Reply<Vec<MessageNode>>,
    },
    AppendEvent {
        session_id: String,
        kind: EventKind,
        payload: serde_json::Value,
        reply: Reply<Event>,
    },
    ValidateController {
        session_id: String,
        client_id: String,
        lease_epoch: u64,
        reply: Reply<bool>,
    },
    AppendCompaction {
        session_id: String,
        compaction: Compaction,
        reply: Reply<()>,
    },
    LatestCompaction {
        session_id: String,
        reply: Reply<Option<Compaction>>,
    },
    ConfigGetDefinition {
        config_key: String,
        reply: ConfigReply<Option<ConfigDefinition>>,
    },
    ConfigListDefinitions {
        filter: ConfigFilter,
        reply: ConfigReply<Vec<ConfigDefinition>>,
    },
    ConfigGetValue {
        config_key: String,
        scope_type: ConfigScopeType,
        scope_id: String,
        reply: ConfigReply<Option<ConfigValue>>,
    },
    ConfigListValues {
        config_key: String,
        reply: ConfigReply<Vec<ConfigValue>>,
    },
    ConfigSetValue {
        write: ConfigWrite,
        reply: ConfigReply<ConfigValue>,
    },
    ConfigDeleteValue {
        config_key: String,
        scope_type: ConfigScopeType,
        scope_id: String,
        reply: ConfigReply<bool>,
    },
    ConfigHistory {
        config_key: String,
        limit: u32,
        reply: ConfigReply<Vec<ConfigHistoryEntry>>,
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
        StoreCommand::AppendMessage {
            session_id,
            role,
            content,
            tool_calls,
            tool_call_id,
            reply,
        } => {
            let _ = reply.send(append_message(
                connection,
                &session_id,
                role,
                content,
                tool_calls,
                tool_call_id,
            ));
        }
        StoreCommand::ListMessages { session_id, reply } => {
            let _ = reply.send(list_messages(connection, &session_id));
        }
        StoreCommand::AppendEvent {
            session_id,
            kind,
            payload,
            reply,
        } => {
            let _ = reply.send(append_event_command(connection, &session_id, kind, payload));
        }
        StoreCommand::ValidateController {
            session_id,
            client_id,
            lease_epoch,
            reply,
        } => {
            let _ = reply.send(validate_controller(
                connection,
                &session_id,
                &client_id,
                lease_epoch,
            ));
        }
        StoreCommand::AppendCompaction {
            session_id,
            compaction,
            reply,
        } => {
            let _ = reply.send(append_compaction(connection, &session_id, compaction));
        }
        StoreCommand::LatestCompaction { session_id, reply } => {
            let _ = reply.send(latest_compaction(connection, &session_id));
        }
        StoreCommand::ConfigGetDefinition { config_key, reply } => {
            let _ = reply.send(config_get_definition(connection, &config_key));
        }
        StoreCommand::ConfigListDefinitions { filter, reply } => {
            let _ = reply.send(config_list_definitions(connection, &filter));
        }
        StoreCommand::ConfigGetValue {
            config_key,
            scope_type,
            scope_id,
            reply,
        } => {
            let _ = reply.send(config_get_value(
                connection,
                &config_key,
                scope_type,
                &scope_id,
            ));
        }
        StoreCommand::ConfigListValues { config_key, reply } => {
            let _ = reply.send(config_list_values(connection, &config_key));
        }
        StoreCommand::ConfigSetValue { write, reply } => {
            let _ = reply.send(config_set_value(connection, write));
        }
        StoreCommand::ConfigDeleteValue {
            config_key,
            scope_type,
            scope_id,
            reply,
        } => {
            let _ = reply.send(config_delete_value(
                connection,
                &config_key,
                scope_type,
                &scope_id,
            ));
        }
        StoreCommand::ConfigHistory {
            config_key,
            limit,
            reply,
        } => {
            let _ = reply.send(config_history(connection, &config_key, limit));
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

fn append_message(
    connection: &mut Connection,
    session_id: &str,
    role: MessageRole,
    content: String,
    tool_calls: Vec<ToolCallSpec>,
    tool_call_id: Option<String>,
) -> Result<MessageNode, StoreError> {
    let transaction = connection.transaction()?;
    ensure_session_exists(&transaction, session_id)?;

    let parent_id: Option<String> = transaction
        .query_row(
            "SELECT id FROM messages WHERE session_id = ?1 ORDER BY rowid DESC LIMIT 1",
            params![session_id],
            |row| row.get(0),
        )
        .optional()?;
    let now = now_ms();
    let message = MessageNode {
        id: new_id(),
        session_id: session_id.to_owned(),
        parent_id,
        role,
        content: content.clone(),
        tool_calls: tool_calls.clone(),
        tool_call_id: tool_call_id.clone(),
        created_at_ms: now,
    };
    let content_json = serde_json::to_string(&content)?;
    let tool_calls_json = serde_json::to_string(&tool_calls)?;
    transaction.execute(
        "INSERT INTO messages (
            id, session_id, parent_id, role, content_json, tool_calls_json, tool_call_id, created_at_ms
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            &message.id,
            &message.session_id,
            &message.parent_id,
            message_role_to_str(role),
            content_json,
            tool_calls_json,
            &tool_call_id,
            to_i64(now)
        ],
    )?;
    transaction.commit()?;
    Ok(message)
}

fn list_messages(
    connection: &Connection,
    session_id: &str,
) -> Result<Vec<MessageNode>, StoreError> {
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

    let mut statement = connection.prepare(&format!(
        "{MESSAGE_SELECT} WHERE session_id = ?1 ORDER BY rowid ASC"
    ))?;
    let rows = statement.query_map(params![session_id], message_from_row)?;
    let mut messages = Vec::new();
    for row in rows {
        messages.push(row?);
    }
    Ok(messages)
}

fn append_event_command(
    connection: &mut Connection,
    session_id: &str,
    kind: EventKind,
    payload: serde_json::Value,
) -> Result<Event, StoreError> {
    let transaction = connection.transaction()?;
    ensure_session_exists(&transaction, session_id)?;
    let now = now_ms();
    let seq = append_event(&transaction, session_id, kind, payload.clone(), now)?;
    transaction.commit()?;
    Ok(Event {
        seq,
        session_id: session_id.to_owned(),
        kind,
        payload,
        created_at_ms: now,
    })
}

fn validate_controller(
    connection: &Connection,
    session_id: &str,
    client_id: &str,
    lease_epoch: u64,
) -> Result<bool, StoreError> {
    let row: Option<(Option<String>, i64)> = connection
        .query_row(
            "SELECT controller_client_id, controller_lease_epoch
             FROM sessions
             WHERE id = ?1",
            params![session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let (current_client_id, current_epoch) =
        row.ok_or_else(|| StoreError::SessionNotFound(session_id.to_owned()))?;
    Ok(current_client_id.as_deref() == Some(client_id) && from_i64(current_epoch) == lease_epoch)
}

fn append_compaction(
    connection: &mut Connection,
    session_id: &str,
    compaction: Compaction,
) -> Result<(), StoreError> {
    let transaction = connection.transaction()?;
    ensure_session_exists(&transaction, session_id)?;
    let compaction_id = new_id();
    let now = now_ms();
    let system_snapshot_json = compaction
        .system_snapshot
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    transaction.execute(
        "INSERT INTO compactions (
            id, session_id, summary, first_kept_message_id, tokens_before, system_snapshot_json, created_at_ms
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            &compaction_id,
            session_id,
            &compaction.summary,
            &compaction.first_kept_message_id,
            to_i64(compaction.tokens_before),
            &system_snapshot_json,
            to_i64(now)
        ],
    )?;

    let mut payload = serde_json::Map::new();
    payload.insert(
        event_payload::COMPACTION_ID.to_owned(),
        serde_json::Value::String(compaction_id),
    );
    payload.insert(
        event_payload::FIRST_KEPT_MESSAGE_ID.to_owned(),
        compaction
            .first_kept_message_id
            .map_or(serde_json::Value::Null, serde_json::Value::String),
    );
    payload.insert(
        event_payload::TOKENS_BEFORE.to_owned(),
        serde_json::Value::from(compaction.tokens_before),
    );
    payload.insert(
        event_payload::SUMMARY.to_owned(),
        serde_json::Value::String(compaction.summary),
    );
    append_event(
        &transaction,
        session_id,
        EventKind::ContextCompacted,
        serde_json::Value::Object(payload),
        now,
    )?;
    transaction.commit()?;
    Ok(())
}

fn latest_compaction(
    connection: &Connection,
    session_id: &str,
) -> Result<Option<Compaction>, StoreError> {
    let row: Option<(String, Option<String>, i64, Option<String>)> = connection
        .query_row(
            "SELECT summary, first_kept_message_id, tokens_before, system_snapshot_json
             FROM compactions
             WHERE session_id = ?1
             ORDER BY rowid DESC
             LIMIT 1",
            params![session_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let Some((summary, first_kept_message_id, tokens_before, system_snapshot_json)) = row else {
        return Ok(None);
    };
    let system_snapshot = system_snapshot_json
        .map(|json| serde_json::from_str(&json))
        .transpose()?;
    Ok(Some(Compaction {
        summary,
        first_kept_message_id,
        tokens_before: from_i64(tokens_before),
        system_snapshot,
    }))
}

fn ensure_session_exists(
    transaction: &Transaction<'_>,
    session_id: &str,
) -> Result<(), StoreError> {
    let exists: Option<i64> = transaction
        .query_row(
            "SELECT 1 FROM sessions WHERE id = ?1",
            params![session_id],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Err(StoreError::SessionNotFound(session_id.to_owned()));
    }
    Ok(())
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
        EventKind::TurnStarted => event_kind::TURN_STARTED,
        EventKind::AssistantMessage => event_kind::ASSISTANT_MESSAGE,
        EventKind::ToolCallStarted => event_kind::TOOL_CALL_STARTED,
        EventKind::ToolCallCompleted => event_kind::TOOL_CALL_COMPLETED,
        EventKind::ApprovalRequested => event_kind::APPROVAL_REQUESTED,
        EventKind::ApprovalResolved => event_kind::APPROVAL_RESOLVED,
        EventKind::TurnCompleted => event_kind::TURN_COMPLETED,
        EventKind::TurnFailed => event_kind::TURN_FAILED,
        EventKind::TurnCancelled => event_kind::TURN_CANCELLED,
        EventKind::ContextCompacted => event_kind::CONTEXT_COMPACTED,
    }
}

fn parse_event_kind(value: &str) -> Option<EventKind> {
    match value {
        event_kind::SESSION_CREATED => Some(EventKind::SessionCreated),
        event_kind::CONTROLLER_CLAIMED => Some(EventKind::ControllerClaimed),
        event_kind::CONTROLLER_RELEASED => Some(EventKind::ControllerReleased),
        event_kind::CONTROLLER_TRANSFERRED => Some(EventKind::ControllerTransferred),
        event_kind::TURN_STARTED => Some(EventKind::TurnStarted),
        event_kind::ASSISTANT_MESSAGE => Some(EventKind::AssistantMessage),
        event_kind::TOOL_CALL_STARTED => Some(EventKind::ToolCallStarted),
        event_kind::TOOL_CALL_COMPLETED => Some(EventKind::ToolCallCompleted),
        event_kind::APPROVAL_REQUESTED => Some(EventKind::ApprovalRequested),
        event_kind::APPROVAL_RESOLVED => Some(EventKind::ApprovalResolved),
        event_kind::TURN_COMPLETED => Some(EventKind::TurnCompleted),
        event_kind::TURN_FAILED => Some(EventKind::TurnFailed),
        event_kind::TURN_CANCELLED => Some(EventKind::TurnCancelled),
        event_kind::CONTEXT_COMPACTED => Some(EventKind::ContextCompacted),
        _ => None,
    }
}

fn message_from_row(row: &Row<'_>) -> rusqlite::Result<MessageNode> {
    let role_value: String = row.get(3)?;
    let role = parse_message_role(&role_value).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            3,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown message role: {role_value}"),
            )),
        )
    })?;
    let content_json: String = row.get(4)?;
    let content = serde_json::from_str(&content_json).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(error))
    })?;
    let tool_calls_json: String = row.get(5)?;
    let tool_calls = serde_json::from_str(&tool_calls_json).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(error))
    })?;
    Ok(MessageNode {
        id: row.get(0)?,
        session_id: row.get(1)?,
        parent_id: row.get(2)?,
        role,
        content,
        tool_calls,
        tool_call_id: row.get(6)?,
        created_at_ms: from_i64(row.get::<_, i64>(7)?),
    })
}

fn message_role_to_str(role: MessageRole) -> &'static str {
    match role {
        MessageRole::System => message_role::SYSTEM,
        MessageRole::User => message_role::USER,
        MessageRole::Assistant => message_role::ASSISTANT,
        MessageRole::Tool => message_role::TOOL,
    }
}

fn parse_message_role(value: &str) -> Option<MessageRole> {
    match value {
        message_role::SYSTEM => Some(MessageRole::System),
        message_role::USER => Some(MessageRole::User),
        message_role::ASSISTANT => Some(MessageRole::Assistant),
        message_role::TOOL => Some(MessageRole::Tool),
        _ => None,
    }
}

const CONFIG_DEFINITION_SELECT: &str = r#"
SELECT config_key, category, tags_json, value_type, default_value_json, description,
       constraints_json, is_secret_ref, is_editable, created_at_ms, updated_at_ms
FROM config_definitions
"#;
const CONFIG_VALUE_SELECT: &str = r#"
SELECT config_key, scope_type, scope_id, value_json, version, created_at_ms, updated_at_ms
FROM config_values
"#;
const CONFIG_HISTORY_SELECT: &str = r#"
SELECT id, config_key, scope_type, scope_id, old_value_json, new_value_json, actor, reason,
       created_at_ms
FROM config_history
"#;

fn config_get_definition(
    connection: &Connection,
    config_key: &str,
) -> Result<Option<ConfigDefinition>, ConfigError> {
    connection
        .query_row(
            &format!("{CONFIG_DEFINITION_SELECT} WHERE config_key = ?1"),
            params![config_key],
            config_definition_from_row,
        )
        .optional()
        .map_err(config_db_error)
}

fn config_list_definitions(
    connection: &Connection,
    filter: &ConfigFilter,
) -> Result<Vec<ConfigDefinition>, ConfigError> {
    let mut statement = connection
        .prepare(&format!(
            "{CONFIG_DEFINITION_SELECT} ORDER BY category ASC, config_key ASC"
        ))
        .map_err(config_db_error)?;
    let rows = statement
        .query_map([], config_definition_from_row)
        .map_err(config_db_error)?;
    let mut definitions = Vec::new();
    for row in rows {
        let definition = row.map_err(config_db_error)?;
        if filter
            .category
            .as_deref()
            .is_some_and(|category| category != definition.category)
        {
            continue;
        }
        if filter
            .tag
            .as_deref()
            .is_some_and(|tag| !definition.tags.iter().any(|candidate| candidate == tag))
        {
            continue;
        }
        definitions.push(definition);
    }
    Ok(definitions)
}

fn config_get_value(
    connection: &Connection,
    config_key: &str,
    scope_type: ConfigScopeType,
    scope_id: &str,
) -> Result<Option<ConfigValue>, ConfigError> {
    connection
        .query_row(
            &format!(
                "{CONFIG_VALUE_SELECT} WHERE config_key = ?1 AND scope_type = ?2 AND scope_id = ?3"
            ),
            params![config_key, scope_type.as_str(), scope_id],
            config_value_from_row,
        )
        .optional()
        .map_err(config_db_error)
}

fn config_list_values(
    connection: &Connection,
    config_key: &str,
) -> Result<Vec<ConfigValue>, ConfigError> {
    let mut statement = connection
        .prepare(&format!(
            "{CONFIG_VALUE_SELECT} WHERE config_key = ?1 ORDER BY updated_at_ms ASC"
        ))
        .map_err(config_db_error)?;
    let rows = statement
        .query_map(params![config_key], config_value_from_row)
        .map_err(config_db_error)?;
    let mut values = Vec::new();
    for row in rows {
        values.push(row.map_err(config_db_error)?);
    }
    Ok(values)
}

fn config_set_value(
    connection: &mut Connection,
    write: ConfigWrite,
) -> Result<ConfigValue, ConfigError> {
    let transaction = connection.transaction().map_err(config_db_error)?;
    let definition = config_get_definition(&transaction, &write.config_key)?
        .ok_or_else(|| ConfigError::DefinitionNotFound(write.config_key.clone()))?;
    if !definition.is_editable || write.scope_type == ConfigScopeType::System {
        return Err(ConfigError::ReadOnly(write.config_key));
    }
    let existing = config_get_value(
        &transaction,
        &write.config_key,
        write.scope_type,
        &write.scope_id,
    )?;
    let now = now_ms();
    let (version, created_at_ms) = match &existing {
        Some(current) => {
            if let Some(expected) = write.expected_version
                && expected != current.version
            {
                return Err(ConfigError::VersionConflict {
                    expected,
                    actual: current.version,
                });
            }
            (current.version.saturating_add(1), current.created_at_ms)
        }
        None => {
            if let Some(expected) = write.expected_version
                && expected != 0
            {
                return Err(ConfigError::VersionConflict {
                    expected,
                    actual: 0,
                });
            }
            (1, now)
        }
    };

    let value_json = serde_json::to_string(&write.value).map_err(config_json_error)?;
    if existing.is_some() {
        transaction
            .execute(
                "UPDATE config_values
                 SET value_json = ?1, version = ?2, updated_at_ms = ?3
                 WHERE config_key = ?4 AND scope_type = ?5 AND scope_id = ?6",
                params![
                    &value_json,
                    to_i64(version),
                    to_i64(now),
                    &write.config_key,
                    write.scope_type.as_str(),
                    &write.scope_id
                ],
            )
            .map_err(config_db_error)?;
    } else {
        transaction
            .execute(
                "INSERT INTO config_values (
                    id, config_key, scope_type, scope_id, value_json, version, created_at_ms, updated_at_ms
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    new_id(),
                    &write.config_key,
                    write.scope_type.as_str(),
                    &write.scope_id,
                    &value_json,
                    to_i64(version),
                    to_i64(created_at_ms),
                    to_i64(now)
                ],
            )
            .map_err(config_db_error)?;
    }

    let old_value_json = existing
        .as_ref()
        .map(|value| serde_json::to_string(&value.value))
        .transpose()
        .map_err(config_json_error)?;
    transaction
        .execute(
            "INSERT INTO config_history (
                id, config_key, scope_type, scope_id, old_value_json, new_value_json, actor, reason, created_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                new_id(),
                &write.config_key,
                write.scope_type.as_str(),
                &write.scope_id,
                &old_value_json,
                &value_json,
                &write.actor,
                &write.reason,
                to_i64(now)
            ],
        )
        .map_err(config_db_error)?;
    transaction.commit().map_err(config_db_error)?;

    Ok(ConfigValue {
        config_key: write.config_key,
        scope_type: write.scope_type,
        scope_id: write.scope_id,
        value: write.value,
        version,
        created_at_ms,
        updated_at_ms: now,
    })
}

fn config_delete_value(
    connection: &mut Connection,
    config_key: &str,
    scope_type: ConfigScopeType,
    scope_id: &str,
) -> Result<bool, ConfigError> {
    let transaction = connection.transaction().map_err(config_db_error)?;
    let existing = config_get_value(&transaction, config_key, scope_type, scope_id)?;
    let Some(existing) = existing else {
        return Ok(false);
    };
    transaction
        .execute(
            "DELETE FROM config_values WHERE config_key = ?1 AND scope_type = ?2 AND scope_id = ?3",
            params![config_key, scope_type.as_str(), scope_id],
        )
        .map_err(config_db_error)?;
    let old_value_json = serde_json::to_string(&existing.value).map_err(config_json_error)?;
    transaction
        .execute(
            "INSERT INTO config_history (
                id, config_key, scope_type, scope_id, old_value_json, new_value_json, actor, reason, created_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7, ?8)",
            params![
                new_id(),
                config_key,
                scope_type.as_str(),
                scope_id,
                old_value_json,
                "system",
                "unset",
                to_i64(now_ms())
            ],
        )
        .map_err(config_db_error)?;
    transaction.commit().map_err(config_db_error)?;
    Ok(true)
}

fn config_history(
    connection: &Connection,
    config_key: &str,
    limit: u32,
) -> Result<Vec<ConfigHistoryEntry>, ConfigError> {
    let limit = clamp_history_limit(limit);
    let mut statement = connection
        .prepare(&format!(
            "{CONFIG_HISTORY_SELECT}
             WHERE config_key = ?1
             ORDER BY created_at_ms DESC, rowid DESC
             LIMIT ?2"
        ))
        .map_err(config_db_error)?;
    let rows = statement
        .query_map(
            params![config_key, i64::from(limit)],
            config_history_from_row,
        )
        .map_err(config_db_error)?;
    let mut history = Vec::new();
    for row in rows {
        history.push(row.map_err(config_db_error)?);
    }
    Ok(history)
}

fn config_definition_from_row(row: &Row<'_>) -> rusqlite::Result<ConfigDefinition> {
    let tags_json: String = row.get(2)?;
    let tags: Vec<String> = serde_json::from_str(&tags_json).map_err(json_column_error(2))?;
    let value_type_raw: String = row.get(3)?;
    let value_type = ConfigValueType::parse(&value_type_raw).ok_or_else(|| {
        invalid_column_error(3, format!("unknown config value type: {value_type_raw}"))
    })?;
    let default_raw: String = row.get(4)?;
    let default_value = serde_json::from_str(&default_raw).map_err(json_column_error(4))?;
    let constraints_raw: String = row.get(6)?;
    let constraints = serde_json::from_str(&constraints_raw).map_err(json_column_error(6))?;
    Ok(ConfigDefinition {
        config_key: row.get(0)?,
        category: row.get(1)?,
        tags,
        value_type,
        default_value,
        description: row.get(5)?,
        constraints,
        is_secret_ref: row.get::<_, i64>(7)? != 0,
        is_editable: row.get::<_, i64>(8)? != 0,
        created_at_ms: from_i64(row.get::<_, i64>(9)?),
        updated_at_ms: from_i64(row.get::<_, i64>(10)?),
    })
}

fn config_value_from_row(row: &Row<'_>) -> rusqlite::Result<ConfigValue> {
    let scope_raw: String = row.get(1)?;
    let scope_type = ConfigScopeType::parse(&scope_raw).ok_or_else(|| {
        invalid_column_error(1, format!("unknown config scope type: {scope_raw}"))
    })?;
    let value_raw: String = row.get(3)?;
    let value = serde_json::from_str(&value_raw).map_err(json_column_error(3))?;
    Ok(ConfigValue {
        config_key: row.get(0)?,
        scope_type,
        scope_id: row.get(2)?,
        value,
        version: from_i64(row.get::<_, i64>(4)?),
        created_at_ms: from_i64(row.get::<_, i64>(5)?),
        updated_at_ms: from_i64(row.get::<_, i64>(6)?),
    })
}

fn config_history_from_row(row: &Row<'_>) -> rusqlite::Result<ConfigHistoryEntry> {
    let scope_raw: String = row.get(2)?;
    let scope_type = ConfigScopeType::parse(&scope_raw).ok_or_else(|| {
        invalid_column_error(2, format!("unknown config scope type: {scope_raw}"))
    })?;
    let old_value = row
        .get::<_, Option<String>>(4)?
        .map(|raw| serde_json::from_str(&raw).map_err(json_column_error(4)))
        .transpose()?;
    let new_value = row
        .get::<_, Option<String>>(5)?
        .map(|raw| serde_json::from_str(&raw).map_err(json_column_error(5)))
        .transpose()?;
    Ok(ConfigHistoryEntry {
        id: row.get(0)?,
        config_key: row.get(1)?,
        scope_type,
        scope_id: row.get(3)?,
        old_value,
        new_value,
        actor: row.get(6)?,
        reason: row.get(7)?,
        created_at_ms: from_i64(row.get::<_, i64>(8)?),
    })
}

fn config_db_error(error: rusqlite::Error) -> ConfigError {
    ConfigError::Store(error.to_string())
}

fn config_json_error(error: serde_json::Error) -> ConfigError {
    ConfigError::Store(format!("配置 JSON 序列化失败：{error}"))
}

fn json_column_error(column: usize) -> impl Fn(serde_json::Error) -> rusqlite::Error + Copy {
    move |error| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    }
}

fn invalid_column_error(column: usize, message: String) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        column,
        rusqlite::types::Type::Text,
        Box::new(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            message,
        )),
    )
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
