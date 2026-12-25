//! Repository 实现：使用 SeaORM Entity/Query Builder 访问 SQLite。
//!
//! 每个实现只负责一个聚合或一个明确的数据边界，不包含业务规则；
//! 事务边界、版本 CAS 与 Outbox 原子写入在此层保证。

use oc_protocol::{
    Compaction, ControllerClaimResult, ControllerMutationResult, CreateSessionParams, Event,
    EventKind, ListEventsResult, MessageNode, MessageRole, Project, Session, ToolCallSpec,
};
use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait,
    IntoActiveModel, PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, TransactionTrait,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::config_system::{
    ConfigDefinition, ConfigError, ConfigFilter, ConfigHistoryEntry, ConfigScopeType, ConfigValue,
    ConfigWrite, clamp_history_limit,
};
use crate::domain::error::StoreError;
use crate::domain::models::{
    ApprovalRecord, ApprovalResolution, OutboxEvent, RUN_SNAPSHOT_VERSION, RunSnapshot, SpillRef,
};
use crate::domain::repositories::{
    ApprovalRepository, CompactionRepository, ConfigRepository, ControllerLeaseRepository,
    EventRepository, MessageRepository, OutboxRepository, ProjectRepository, RepoFuture,
    RunSnapshotRepository, SessionRepository, SpillRepository,
};
use crate::harness::clock::{Clock, SystemClock};
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

const OUTBOX_TOPIC_CONFIG_CHANGED: &str = "config.changed";
const UNSET_ACTOR: &str = "system";
const UNSET_REASON: &str = "unset";
const EXPIRED_DECISION: &str = "expired";

fn now_ms() -> u64 {
    SystemClock.now_ms()
}

fn new_id() -> String {
    Uuid::new_v4().to_string()
}

fn config_db_err(error: sea_orm::DbErr) -> ConfigError {
    ConfigError::Store(error.to_string())
}

fn config_json_err(error: serde_json::Error) -> ConfigError {
    ConfigError::Store(format!("配置 JSON 处理失败：{error}"))
}

fn rowid() -> Expr {
    Expr::cust("rowid")
}

async fn ensure_session_exists<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
) -> Result<(), StoreError> {
    let session = entities::session::Entity::find_by_id(session_id)
        .one(connection)
        .await?;
    if session.is_none() {
        return Err(StoreError::SessionNotFound(session_id.to_owned()));
    }
    Ok(())
}

/// 在给定连接/事务内追加事件，返回分配到的会话内序号。
pub(crate) async fn append_event_in_connection<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
    kind: EventKind,
    payload: Value,
    created_at_ms: u64,
) -> Result<u64, StoreError> {
    let last = entities::event::Entity::find()
        .filter(entities::event::Column::SessionId.eq(session_id))
        .order_by_desc(entities::event::Column::Seq)
        .one(connection)
        .await?;
    let next_seq = last.map_or(1, |model| mappers::to_u64(model.seq).saturating_add(1));
    let payload_json = serde_json::to_string(&payload)?;
    entities::event::ActiveModel {
        session_id: ActiveValue::Set(session_id.to_owned()),
        seq: ActiveValue::Set(mappers::to_i64(next_seq)),
        kind: ActiveValue::Set(mappers::event_kind_to_str(kind).to_owned()),
        payload_json: ActiveValue::Set(payload_json),
        created_at_ms: ActiveValue::Set(mappers::to_i64(created_at_ms)),
    }
    .insert(connection)
    .await?;
    Ok(next_seq)
}

/// SQLite 项目仓储实现。
#[derive(Clone)]
pub struct SqliteProjectRepository {
    db: DatabaseConnection,
}

impl SqliteProjectRepository {
    /// 使用共享数据库连接创建仓储。
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }
}

impl ProjectRepository for SqliteProjectRepository {
    fn add_project(
        &self,
        path: String,
        name: String,
    ) -> RepoFuture<'_, Result<Project, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let canonical = std::fs::canonicalize(&path)
                .map_err(|_| StoreError::ProjectPathNotFound(path.clone()))?;
            if !canonical.is_dir() {
                return Err(StoreError::ProjectPathNotDirectory(path));
            }
            let canonical_path = canonical.to_string_lossy().into_owned();
            if let Some(existing) = entities::project::Entity::find()
                .filter(entities::project::Column::Path.eq(&canonical_path))
                .one(&db)
                .await?
            {
                return Ok(mappers::project_to_domain(existing));
            }
            let active = entities::project::ActiveModel {
                id: ActiveValue::Set(new_id()),
                path: ActiveValue::Set(canonical_path),
                name: ActiveValue::Set(name),
                created_at_ms: ActiveValue::Set(mappers::to_i64(now_ms())),
            };
            let model = active.insert(&db).await?;
            Ok(mappers::project_to_domain(model))
        })
    }

    fn list_projects(&self) -> RepoFuture<'_, Result<Vec<Project>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let models = entities::project::Entity::find()
                .order_by_asc(entities::project::Column::CreatedAtMs)
                .order_by_asc(entities::project::Column::Id)
                .all(&db)
                .await?;
            Ok(models.into_iter().map(mappers::project_to_domain).collect())
        })
    }
}

/// SQLite 会话仓储实现。
#[derive(Clone)]
pub struct SqliteSessionRepository {
    db: DatabaseConnection,
}

impl SqliteSessionRepository {
    /// 使用共享数据库连接创建仓储。
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }
}

impl SessionRepository for SqliteSessionRepository {
    fn create_session(
        &self,
        params: CreateSessionParams,
    ) -> RepoFuture<'_, Result<Session, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let tx = db.begin().await?;
            let project = entities::project::Entity::find_by_id(&params.project_id)
                .one(&tx)
                .await?
                .ok_or_else(|| StoreError::ProjectNotFound(params.project_id.clone()))?;
            let session_id = new_id();
            let now = now_ms();
            let cwd = match &params.worktree {
                Some(worktree) => worktree.path.clone(),
                None => params.cwd.clone().unwrap_or_else(|| project.path.clone()),
            };
            entities::session::ActiveModel {
                id: ActiveValue::Set(session_id.clone()),
                project_id: ActiveValue::Set(params.project_id.clone()),
                title: ActiveValue::Set(params.title.clone()),
                cwd: ActiveValue::Set(cwd.clone()),
                controller_client_id: ActiveValue::Set(None),
                controller_lease_epoch: ActiveValue::Set(0),
                created_at_ms: ActiveValue::Set(mappers::to_i64(now)),
                updated_at_ms: ActiveValue::Set(mappers::to_i64(now)),
            }
            .insert(&tx)
            .await?;
            if let Some(worktree) = &params.worktree {
                entities::worktree::ActiveModel {
                    session_id: ActiveValue::Set(session_id.clone()),
                    branch: ActiveValue::Set(worktree.branch.clone()),
                    base_branch: ActiveValue::Set(worktree.base_branch.clone()),
                    path: ActiveValue::Set(worktree.path.clone()),
                    created_at_ms: ActiveValue::Set(mappers::to_i64(now)),
                }
                .insert(&tx)
                .await?;
            }
            let payload = json!({
                crate::constants::event_payload::TITLE: params.title.clone(),
                crate::constants::event_payload::CWD: cwd.clone(),
            });
            append_event_in_connection(&tx, &session_id, EventKind::SessionCreated, payload, now)
                .await?;
            tx.commit().await?;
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
        })
    }

    fn get_session(&self, session_id: &str) -> RepoFuture<'_, Result<Option<Session>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let session = entities::session::Entity::find_by_id(&session_id)
                .one(&db)
                .await?;
            let Some(session) = session else {
                return Ok(None);
            };
            let worktree = entities::worktree::Entity::find_by_id(&session_id)
                .one(&db)
                .await?;
            Ok(Some(mappers::session_to_domain(session, worktree)))
        })
    }

    fn list_sessions(&self) -> RepoFuture<'_, Result<Vec<Session>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let sessions = entities::session::Entity::find()
                .order_by_asc(entities::session::Column::CreatedAtMs)
                .order_by_asc(entities::session::Column::Id)
                .all(&db)
                .await?;
            let worktrees = entities::worktree::Entity::find().all(&db).await?;
            let mut worktrees_by_session: std::collections::HashMap<_, _> = worktrees
                .into_iter()
                .map(|worktree| (worktree.session_id.clone(), worktree))
                .collect();
            Ok(sessions
                .into_iter()
                .map(|session| {
                    let worktree = worktrees_by_session.remove(&session.id);
                    mappers::session_to_domain(session, worktree)
                })
                .collect())
        })
    }

    fn session_count(&self) -> RepoFuture<'_, Result<u64, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let count = entities::session::Entity::find().count(&db).await?;
            Ok(count)
        })
    }
}

/// SQLite controller 租约仓储实现。
#[derive(Clone)]
pub struct SqliteControllerLeaseRepository {
    db: DatabaseConnection,
}

impl SqliteControllerLeaseRepository {
    /// 使用共享数据库连接创建仓储。
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }
}

impl ControllerLeaseRepository for SqliteControllerLeaseRepository {
    fn claim_controller(
        &self,
        session_id: &str,
        client_id: &str,
    ) -> RepoFuture<'_, Result<ControllerClaimResult, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let client_id = client_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            let model = entities::session::Entity::find_by_id(&session_id)
                .one(&tx)
                .await?
                .ok_or_else(|| StoreError::SessionNotFound(session_id.clone()))?;
            let current_epoch = mappers::to_u64(model.controller_lease_epoch);
            if let Some(current_client) = model.controller_client_id.clone() {
                let result = ControllerClaimResult {
                    leased: current_client == client_id,
                    controller: Some(oc_protocol::SessionController {
                        client_id: current_client,
                        lease_epoch: current_epoch,
                    }),
                };
                tx.commit().await?;
                return Ok(result);
            }
            let next_epoch = current_epoch.saturating_add(1);
            let now = now_ms();
            let mut active = model.into_active_model();
            active.controller_client_id = ActiveValue::Set(Some(client_id.clone()));
            active.controller_lease_epoch = ActiveValue::Set(mappers::to_i64(next_epoch));
            active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now));
            active.update(&tx).await?;
            let payload = controller_payload(&client_id, next_epoch);
            append_event_in_connection(
                &tx,
                &session_id,
                EventKind::ControllerClaimed,
                payload,
                now,
            )
            .await?;
            tx.commit().await?;
            Ok(ControllerClaimResult {
                leased: true,
                controller: Some(oc_protocol::SessionController {
                    client_id,
                    lease_epoch: next_epoch,
                }),
            })
        })
    }

    fn release_controller(
        &self,
        session_id: &str,
        client_id: &str,
        lease_epoch: u64,
    ) -> RepoFuture<'_, Result<ControllerMutationResult, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let client_id = client_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            let model = entities::session::Entity::find_by_id(&session_id)
                .one(&tx)
                .await?
                .ok_or_else(|| StoreError::SessionNotFound(session_id.clone()))?;
            let current =
                model
                    .controller_client_id
                    .clone()
                    .map(|current| oc_protocol::SessionController {
                        client_id: current,
                        lease_epoch: mappers::to_u64(model.controller_lease_epoch),
                    });
            let matches = current.as_ref().is_some_and(|controller| {
                controller.client_id == client_id && controller.lease_epoch == lease_epoch
            });
            if !matches {
                tx.commit().await?;
                return Ok(ControllerMutationResult {
                    applied: false,
                    controller: current,
                });
            }
            let now = now_ms();
            let mut active = model.into_active_model();
            active.controller_client_id = ActiveValue::Set(None);
            active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now));
            active.update(&tx).await?;
            append_event_in_connection(
                &tx,
                &session_id,
                EventKind::ControllerReleased,
                controller_payload(&client_id, lease_epoch),
                now,
            )
            .await?;
            tx.commit().await?;
            Ok(ControllerMutationResult {
                applied: true,
                controller: None,
            })
        })
    }

    fn transfer_controller(
        &self,
        session_id: &str,
        from_client_id: &str,
        to_client_id: &str,
        lease_epoch: u64,
    ) -> RepoFuture<'_, Result<ControllerMutationResult, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let from_client_id = from_client_id.to_owned();
        let to_client_id = to_client_id.to_owned();
        Box::pin(async move {
            if to_client_id.trim().is_empty() || to_client_id == from_client_id {
                return Err(StoreError::InvalidControllerTransfer(
                    "目标客户端不能为空且不能与当前 controller 相同",
                ));
            }
            let tx = db.begin().await?;
            let model = entities::session::Entity::find_by_id(&session_id)
                .one(&tx)
                .await?
                .ok_or_else(|| StoreError::SessionNotFound(session_id.clone()))?;
            let current =
                model
                    .controller_client_id
                    .clone()
                    .map(|current| oc_protocol::SessionController {
                        client_id: current,
                        lease_epoch: mappers::to_u64(model.controller_lease_epoch),
                    });
            let matches = current.as_ref().is_some_and(|controller| {
                controller.client_id == from_client_id && controller.lease_epoch == lease_epoch
            });
            if !matches {
                tx.commit().await?;
                return Ok(ControllerMutationResult {
                    applied: false,
                    controller: current,
                });
            }
            let next_epoch = lease_epoch.saturating_add(1);
            let now = now_ms();
            let mut active = model.into_active_model();
            active.controller_client_id = ActiveValue::Set(Some(to_client_id.clone()));
            active.controller_lease_epoch = ActiveValue::Set(mappers::to_i64(next_epoch));
            active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now));
            active.update(&tx).await?;
            let payload = json!({
                crate::constants::event_payload::FROM_CLIENT_ID: from_client_id,
                crate::constants::event_payload::TO_CLIENT_ID: to_client_id.clone(),
                crate::constants::event_payload::LEASE_EPOCH: next_epoch,
            });
            append_event_in_connection(
                &tx,
                &session_id,
                EventKind::ControllerTransferred,
                payload,
                now,
            )
            .await?;
            tx.commit().await?;
            Ok(ControllerMutationResult {
                applied: true,
                controller: Some(oc_protocol::SessionController {
                    client_id: to_client_id,
                    lease_epoch: next_epoch,
                }),
            })
        })
    }

    fn validate_controller(
        &self,
        session_id: &str,
        client_id: &str,
        lease_epoch: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let client_id = client_id.to_owned();
        Box::pin(async move {
            let model = entities::session::Entity::find_by_id(&session_id)
                .one(&db)
                .await?
                .ok_or(StoreError::SessionNotFound(session_id))?;
            Ok(
                model.controller_client_id.as_deref() == Some(client_id.as_str())
                    && mappers::to_u64(model.controller_lease_epoch) == lease_epoch,
            )
        })
    }
}

fn controller_payload(client_id: &str, lease_epoch: u64) -> Value {
    json!({
        crate::constants::event_payload::CLIENT_ID: client_id,
        crate::constants::event_payload::LEASE_EPOCH: lease_epoch,
    })
}

/// SQLite 消息仓储实现。
#[derive(Clone)]
pub struct SqliteMessageRepository {
    db: DatabaseConnection,
}

impl SqliteMessageRepository {
    /// 使用共享数据库连接创建仓储。
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }
}

impl MessageRepository for SqliteMessageRepository {
    fn append_message(
        &self,
        session_id: &str,
        role: MessageRole,
        content: String,
        tool_calls: Vec<ToolCallSpec>,
        tool_call_id: Option<String>,
    ) -> RepoFuture<'_, Result<MessageNode, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            ensure_session_exists(&tx, &session_id).await?;
            let parent_id = entities::message::Entity::find()
                .filter(entities::message::Column::SessionId.eq(&session_id))
                .order_by_desc(rowid())
                .one(&tx)
                .await?
                .map(|message| message.id);
            let now = now_ms();
            let message = MessageNode {
                id: new_id(),
                session_id: session_id.clone(),
                parent_id: parent_id.clone(),
                role,
                content: content.clone(),
                tool_calls: tool_calls.clone(),
                tool_call_id: tool_call_id.clone(),
                created_at_ms: now,
            };
            entities::message::ActiveModel {
                id: ActiveValue::Set(message.id.clone()),
                session_id: ActiveValue::Set(session_id),
                parent_id: ActiveValue::Set(parent_id),
                role: ActiveValue::Set(mappers::message_role_to_str(role).to_owned()),
                content_json: ActiveValue::Set(serde_json::to_string(&content)?),
                created_at_ms: ActiveValue::Set(mappers::to_i64(now)),
                tool_calls_json: ActiveValue::Set(serde_json::to_string(&tool_calls)?),
                tool_call_id: ActiveValue::Set(tool_call_id),
            }
            .insert(&tx)
            .await?;
            tx.commit().await?;
            Ok(message)
        })
    }

    fn list_messages(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<MessageNode>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            ensure_session_exists(&db, &session_id).await?;
            let models = entities::message::Entity::find()
                .filter(entities::message::Column::SessionId.eq(&session_id))
                .order_by_asc(rowid())
                .all(&db)
                .await?;
            let mut messages = Vec::with_capacity(models.len());
            for model in models {
                messages.push(mappers::message_to_domain(model)?);
            }
            Ok(messages)
        })
    }
}

/// SQLite 事件仓储实现。
#[derive(Clone)]
pub struct SqliteEventRepository {
    db: DatabaseConnection,
}

impl SqliteEventRepository {
    /// 使用共享数据库连接创建仓储。
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }
}

impl EventRepository for SqliteEventRepository {
    fn append_event(
        &self,
        session_id: &str,
        kind: EventKind,
        payload: Value,
    ) -> RepoFuture<'_, Result<Event, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            ensure_session_exists(&tx, &session_id).await?;
            let now = now_ms();
            let seq =
                append_event_in_connection(&tx, &session_id, kind, payload.clone(), now).await?;
            tx.commit().await?;
            Ok(Event {
                seq,
                session_id,
                kind,
                payload,
                created_at_ms: now,
            })
        })
    }

    fn list_events(
        &self,
        session_id: &str,
        after_seq: u64,
        limit: u32,
    ) -> RepoFuture<'_, Result<ListEventsResult, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            ensure_session_exists(&db, &session_id).await?;
            let page_size = limit.max(1);
            let models = entities::event::Entity::find()
                .filter(entities::event::Column::SessionId.eq(&session_id))
                .filter(entities::event::Column::Seq.gt(mappers::to_i64(after_seq)))
                .order_by_asc(entities::event::Column::Seq)
                .limit(u64::from(page_size))
                .all(&db)
                .await?;
            let mut events = Vec::with_capacity(models.len());
            for model in models {
                events.push(mappers::event_to_domain(model)?);
            }
            let next_after_seq = events.last().map_or(after_seq, |event| event.seq);
            Ok(ListEventsResult {
                events,
                next_after_seq,
                requires_snapshot: false,
            })
        })
    }
}

/// SQLite 压缩仓储实现。
#[derive(Clone)]
pub struct SqliteCompactionRepository {
    db: DatabaseConnection,
}

impl SqliteCompactionRepository {
    /// 使用共享数据库连接创建仓储。
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }
}

impl CompactionRepository for SqliteCompactionRepository {
    fn append_compaction(
        &self,
        session_id: &str,
        compaction: Compaction,
    ) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            ensure_session_exists(&tx, &session_id).await?;
            let compaction_id = new_id();
            let now = now_ms();
            mappers::compaction_to_model(
                compaction_id.clone(),
                session_id.clone(),
                &compaction,
                now,
            )?
            .insert(&tx)
            .await?;
            let payload = json!({
                crate::constants::event_payload::COMPACTION_ID: compaction_id,
                crate::constants::event_payload::FIRST_KEPT_MESSAGE_ID: compaction.first_kept_message_id,
                crate::constants::event_payload::TOKENS_BEFORE: compaction.tokens_before,
                crate::constants::event_payload::SUMMARY: compaction.summary,
            });
            append_event_in_connection(&tx, &session_id, EventKind::ContextCompacted, payload, now)
                .await?;
            tx.commit().await?;
            Ok(())
        })
    }

    fn latest_compaction(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Option<Compaction>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let model = entities::compaction::Entity::find()
                .filter(entities::compaction::Column::SessionId.eq(&session_id))
                .order_by_desc(entities::compaction::Column::CreatedAtMs)
                .order_by_desc(rowid())
                .one(&db)
                .await?;
            model.map(mappers::compaction_to_domain).transpose()
        })
    }
}

/// SQLite 配置中心仓储实现。
#[derive(Clone)]
pub struct SqliteConfigRepository {
    db: DatabaseConnection,
}

impl SqliteConfigRepository {
    /// 使用共享数据库连接创建仓储。
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }
}

impl ConfigRepository for SqliteConfigRepository {
    fn get_definition(
        &self,
        config_key: &str,
    ) -> RepoFuture<'_, Result<Option<ConfigDefinition>, ConfigError>> {
        let db = self.db.clone();
        let config_key = config_key.to_owned();
        Box::pin(async move {
            let model = entities::config_definition::Entity::find_by_id(&config_key)
                .one(&db)
                .await
                .map_err(config_db_err)?;
            model.map(mappers::config_definition_to_domain).transpose()
        })
    }

    fn list_definitions(
        &self,
        filter: ConfigFilter,
    ) -> RepoFuture<'_, Result<Vec<ConfigDefinition>, ConfigError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let models = entities::config_definition::Entity::find()
                .order_by_asc(entities::config_definition::Column::Category)
                .order_by_asc(entities::config_definition::Column::ConfigKey)
                .all(&db)
                .await
                .map_err(config_db_err)?;
            let mut definitions = Vec::with_capacity(models.len());
            for model in models {
                let definition = mappers::config_definition_to_domain(model)?;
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
        })
    }

    fn get_value(
        &self,
        config_key: &str,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> RepoFuture<'_, Result<Option<ConfigValue>, ConfigError>> {
        let db = self.db.clone();
        let config_key = config_key.to_owned();
        let scope_id = scope_id.to_owned();
        Box::pin(async move {
            let model = find_config_value(&db, &config_key, scope_type, &scope_id).await?;
            model.map(mappers::config_value_to_domain).transpose()
        })
    }

    fn list_values(
        &self,
        config_key: &str,
    ) -> RepoFuture<'_, Result<Vec<ConfigValue>, ConfigError>> {
        let db = self.db.clone();
        let config_key = config_key.to_owned();
        Box::pin(async move {
            let models = entities::config_value::Entity::find()
                .filter(entities::config_value::Column::ConfigKey.eq(&config_key))
                .order_by_asc(entities::config_value::Column::UpdatedAtMs)
                .all(&db)
                .await
                .map_err(config_db_err)?;
            let mut values = Vec::with_capacity(models.len());
            for model in models {
                values.push(mappers::config_value_to_domain(model)?);
            }
            Ok(values)
        })
    }

    fn set_value(&self, write: ConfigWrite) -> RepoFuture<'_, Result<ConfigValue, ConfigError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let tx = db.begin().await.map_err(config_db_err)?;
            let definition_model =
                entities::config_definition::Entity::find_by_id(&write.config_key)
                    .one(&tx)
                    .await
                    .map_err(config_db_err)?
                    .ok_or_else(|| ConfigError::DefinitionNotFound(write.config_key.clone()))?;
            let definition = mappers::config_definition_to_domain(definition_model)?;
            if !definition.is_editable || write.scope_type == ConfigScopeType::System {
                return Err(ConfigError::ReadOnly(write.config_key));
            }
            let existing =
                find_config_value(&tx, &write.config_key, write.scope_type, &write.scope_id)
                    .await?;
            let existing_domain = existing
                .as_ref()
                .map(|model| mappers::config_value_to_domain(model.clone()))
                .transpose()?;
            let now = now_ms();
            let (version, created_at_ms) = match &existing_domain {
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
            let value_json = serde_json::to_string(&write.value).map_err(config_json_err)?;
            if let Some(model) = existing {
                let mut active = model.into_active_model();
                active.value_json = ActiveValue::Set(value_json.clone());
                active.version = ActiveValue::Set(mappers::to_i64(version));
                active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now));
                active.update(&tx).await.map_err(config_db_err)?;
            } else {
                entities::config_value::ActiveModel {
                    id: ActiveValue::Set(new_id()),
                    config_key: ActiveValue::Set(write.config_key.clone()),
                    scope_type: ActiveValue::Set(write.scope_type.as_str().to_owned()),
                    scope_id: ActiveValue::Set(write.scope_id.clone()),
                    value_json: ActiveValue::Set(value_json.clone()),
                    version: ActiveValue::Set(mappers::to_i64(version)),
                    created_at_ms: ActiveValue::Set(mappers::to_i64(created_at_ms)),
                    updated_at_ms: ActiveValue::Set(mappers::to_i64(now)),
                }
                .insert(&tx)
                .await
                .map_err(config_db_err)?;
            }
            let old_value_json = existing_domain
                .as_ref()
                .map(|value| serde_json::to_string(&value.value))
                .transpose()
                .map_err(config_json_err)?;
            entities::config_history::ActiveModel {
                id: ActiveValue::Set(new_id()),
                config_key: ActiveValue::Set(write.config_key.clone()),
                scope_type: ActiveValue::Set(write.scope_type.as_str().to_owned()),
                scope_id: ActiveValue::Set(write.scope_id.clone()),
                old_value_json: ActiveValue::Set(old_value_json),
                new_value_json: ActiveValue::Set(Some(value_json)),
                actor: ActiveValue::Set(write.actor.clone()),
                reason: ActiveValue::Set(write.reason.clone()),
                created_at_ms: ActiveValue::Set(mappers::to_i64(now)),
            }
            .insert(&tx)
            .await
            .map_err(config_db_err)?;
            let outbox_payload = json!({
                "config_key": &write.config_key,
                "scope_type": write.scope_type.as_str(),
                "scope_id": &write.scope_id,
                "version": version,
                "value": &write.value,
            });
            insert_config_outbox(&tx, outbox_payload, now).await?;
            tx.commit().await.map_err(config_db_err)?;
            Ok(ConfigValue {
                config_key: write.config_key,
                scope_type: write.scope_type,
                scope_id: write.scope_id,
                value: write.value,
                version,
                created_at_ms,
                updated_at_ms: now,
            })
        })
    }

    fn delete_value(
        &self,
        config_key: &str,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> RepoFuture<'_, Result<bool, ConfigError>> {
        let db = self.db.clone();
        let config_key = config_key.to_owned();
        let scope_id = scope_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await.map_err(config_db_err)?;
            let existing = find_config_value(&tx, &config_key, scope_type, &scope_id).await?;
            let Some(existing) = existing else {
                return Ok(false);
            };
            let existing_domain = mappers::config_value_to_domain(existing)?;
            entities::config_value::Entity::delete_many()
                .filter(entities::config_value::Column::ConfigKey.eq(&config_key))
                .filter(entities::config_value::Column::ScopeType.eq(scope_type.as_str()))
                .filter(entities::config_value::Column::ScopeId.eq(&scope_id))
                .exec(&tx)
                .await
                .map_err(config_db_err)?;
            let now = now_ms();
            let old_value_json =
                serde_json::to_string(&existing_domain.value).map_err(config_json_err)?;
            entities::config_history::ActiveModel {
                id: ActiveValue::Set(new_id()),
                config_key: ActiveValue::Set(config_key.clone()),
                scope_type: ActiveValue::Set(scope_type.as_str().to_owned()),
                scope_id: ActiveValue::Set(scope_id.clone()),
                old_value_json: ActiveValue::Set(Some(old_value_json)),
                new_value_json: ActiveValue::Set(None),
                actor: ActiveValue::Set(UNSET_ACTOR.to_owned()),
                reason: ActiveValue::Set(Some(UNSET_REASON.to_owned())),
                created_at_ms: ActiveValue::Set(mappers::to_i64(now)),
            }
            .insert(&tx)
            .await
            .map_err(config_db_err)?;
            let outbox_payload = json!({
                "config_key": config_key,
                "scope_type": scope_type.as_str(),
                "scope_id": scope_id,
                "deleted": true,
            });
            insert_config_outbox(&tx, outbox_payload, now).await?;
            tx.commit().await.map_err(config_db_err)?;
            Ok(true)
        })
    }

    fn history(
        &self,
        config_key: &str,
        limit: u32,
    ) -> RepoFuture<'_, Result<Vec<ConfigHistoryEntry>, ConfigError>> {
        let db = self.db.clone();
        let config_key = config_key.to_owned();
        let limit = clamp_history_limit(limit);
        Box::pin(async move {
            let models = entities::config_history::Entity::find()
                .filter(entities::config_history::Column::ConfigKey.eq(&config_key))
                .order_by_desc(entities::config_history::Column::CreatedAtMs)
                .order_by_desc(rowid())
                .limit(u64::from(limit))
                .all(&db)
                .await
                .map_err(config_db_err)?;
            let mut entries = Vec::with_capacity(models.len());
            for model in models {
                entries.push(mappers::config_history_to_domain(model)?);
            }
            Ok(entries)
        })
    }
}

async fn find_config_value<C: ConnectionTrait>(
    connection: &C,
    config_key: &str,
    scope_type: ConfigScopeType,
    scope_id: &str,
) -> Result<Option<entities::config_value::Model>, ConfigError> {
    entities::config_value::Entity::find()
        .filter(entities::config_value::Column::ConfigKey.eq(config_key))
        .filter(entities::config_value::Column::ScopeType.eq(scope_type.as_str()))
        .filter(entities::config_value::Column::ScopeId.eq(scope_id))
        .one(connection)
        .await
        .map_err(config_db_err)
}

async fn insert_config_outbox<C: ConnectionTrait>(
    connection: &C,
    payload: Value,
    now_ms: u64,
) -> Result<(), ConfigError> {
    let payload_json = serde_json::to_string(&payload).map_err(config_json_err)?;
    entities::outbox_event::ActiveModel {
        id: ActiveValue::NotSet,
        topic: ActiveValue::Set(OUTBOX_TOPIC_CONFIG_CHANGED.to_owned()),
        payload_json: ActiveValue::Set(payload_json),
        created_at_ms: ActiveValue::Set(mappers::to_i64(now_ms)),
        dispatched_at_ms: ActiveValue::Set(None),
    }
    .insert(connection)
    .await
    .map_err(config_db_err)?;
    Ok(())
}

/// SQLite 运行快照仓储实现。
#[derive(Clone)]
pub struct SqliteRunSnapshotRepository {
    db: DatabaseConnection,
}

impl SqliteRunSnapshotRepository {
    /// 使用共享数据库连接创建仓储。
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }
}

impl RunSnapshotRepository for SqliteRunSnapshotRepository {
    fn save(&self, snapshot: RunSnapshot) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            if snapshot.version != RUN_SNAPSHOT_VERSION {
                return Err(StoreError::UnsupportedSnapshotVersion {
                    found: snapshot.version,
                    supported: RUN_SNAPSHOT_VERSION,
                });
            }
            let existing = entities::run_snapshot::Entity::find_by_id(&snapshot.run_id)
                .one(&db)
                .await?;
            match existing {
                Some(model) => {
                    let created_at_ms = model.created_at_ms;
                    let mapped = mappers::run_snapshot_to_model(snapshot, Some(created_at_ms))?;
                    let mut active = mapped;
                    active.run_id = ActiveValue::Unchanged(model.run_id);
                    active.update(&db).await?;
                }
                None => {
                    let mapped = mappers::run_snapshot_to_model(snapshot, None)?;
                    mapped.insert(&db).await?;
                }
            }
            Ok(())
        })
    }

    fn load(&self, run_id: &str) -> RepoFuture<'_, Result<Option<RunSnapshot>, StoreError>> {
        let db = self.db.clone();
        let run_id = run_id.to_owned();
        Box::pin(async move {
            let model = entities::run_snapshot::Entity::find_by_id(&run_id)
                .one(&db)
                .await?;
            model.map(mappers::run_snapshot_to_domain).transpose()
        })
    }

    fn list_incomplete(&self) -> RepoFuture<'_, Result<Vec<RunSnapshot>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let models = entities::run_snapshot::Entity::find()
                .filter(entities::run_snapshot::Column::Completed.eq(false))
                .order_by_asc(entities::run_snapshot::Column::UpdatedAtMs)
                .order_by_asc(rowid())
                .all(&db)
                .await?;
            let mut snapshots = Vec::with_capacity(models.len());
            for model in models {
                snapshots.push(mappers::run_snapshot_to_domain(model)?);
            }
            Ok(snapshots)
        })
    }
}

/// SQLite 溢出内容仓储实现。
#[derive(Clone)]
pub struct SqliteSpillRepository {
    db: DatabaseConnection,
}

impl SqliteSpillRepository {
    /// 使用共享数据库连接创建仓储。
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }
}

impl SpillRepository for SqliteSpillRepository {
    fn save(
        &self,
        session_id: Option<&str>,
        tool_name: &str,
        content: String,
    ) -> RepoFuture<'_, Result<SpillRef, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.map(str::to_owned);
        let tool_name = tool_name.to_owned();
        Box::pin(async move {
            let id = new_id();
            let chars = content.chars().count();
            entities::spill::ActiveModel {
                id: ActiveValue::Set(id.clone()),
                session_id: ActiveValue::Set(session_id),
                tool_name: ActiveValue::Set(tool_name),
                content: ActiveValue::Set(content),
                created_at_ms: ActiveValue::Set(mappers::to_i64(now_ms())),
            }
            .insert(&db)
            .await?;
            Ok(SpillRef { id, chars })
        })
    }

    fn load(&self, id: &str) -> RepoFuture<'_, Result<Option<String>, StoreError>> {
        let db = self.db.clone();
        let id = id.to_owned();
        Box::pin(async move {
            let model = entities::spill::Entity::find_by_id(&id).one(&db).await?;
            Ok(model.map(|model| model.content))
        })
    }
}

/// SQLite Outbox 仓储实现。
#[derive(Clone)]
pub struct SqliteOutboxRepository {
    db: DatabaseConnection,
}

impl SqliteOutboxRepository {
    /// 使用共享数据库连接创建仓储。
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }
}

impl OutboxRepository for SqliteOutboxRepository {
    fn list_pending(&self, limit: u32) -> RepoFuture<'_, Result<Vec<OutboxEvent>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let page_size = if limit == 0 { 100 } else { limit.min(1_000) };
            let models = entities::outbox_event::Entity::find()
                .filter(entities::outbox_event::Column::DispatchedAtMs.eq(Option::<i64>::None))
                .order_by_asc(entities::outbox_event::Column::Id)
                .limit(u64::from(page_size))
                .all(&db)
                .await?;
            let mut events = Vec::with_capacity(models.len());
            for model in models {
                events.push(OutboxEvent {
                    id: model.id,
                    topic: model.topic,
                    payload: serde_json::from_str(&model.payload_json)?,
                    created_at_ms: mappers::to_u64(model.created_at_ms),
                });
            }
            Ok(events)
        })
    }

    fn mark_dispatched(&self, id: i64) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            if let Some(model) = entities::outbox_event::Entity::find_by_id(id)
                .one(&db)
                .await?
            {
                let mut active = model.into_active_model();
                active.dispatched_at_ms = ActiveValue::Set(Some(mappers::to_i64(now_ms())));
                active.update(&db).await?;
            }
            Ok(())
        })
    }
}

/// SQLite 审批仓储实现。
#[derive(Clone)]
pub struct SqliteApprovalRepository {
    db: DatabaseConnection,
}

impl SqliteApprovalRepository {
    /// 使用共享数据库连接创建仓储。
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }
}

impl ApprovalRepository for SqliteApprovalRepository {
    fn create_pending(&self, record: ApprovalRecord) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            mappers::approval_to_model(record).insert(&db).await?;
            Ok(())
        })
    }

    fn resolve(
        &self,
        session_id: &str,
        approval_id: &str,
        decision: &str,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<ApprovalResolution, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let approval_id = approval_id.to_owned();
        let decision = decision.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            let model = entities::approval::Entity::find_by_id(&approval_id)
                .one(&tx)
                .await?;
            let Some(model) = model else {
                return Ok(ApprovalResolution::NotFound);
            };
            if model.session_id != session_id {
                return Ok(ApprovalResolution::NotFound);
            }
            if model.decision.is_some() {
                return Ok(ApprovalResolution::AlreadyResolved);
            }
            if model
                .expires_at_ms
                .is_some_and(|expires| expires < mappers::to_i64(now_ms))
            {
                let mut active = model.into_active_model();
                active.decision = ActiveValue::Set(Some(EXPIRED_DECISION.to_owned()));
                active.update(&tx).await?;
                tx.commit().await?;
                return Ok(ApprovalResolution::Expired);
            }
            let mut active = model.into_active_model();
            active.decision = ActiveValue::Set(Some(decision));
            active.update(&tx).await?;
            tx.commit().await?;
            Ok(ApprovalResolution::Resolved)
        })
    }

    fn expire_pending(&self, now_ms: u64) -> RepoFuture<'_, Result<Vec<String>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let tx = db.begin().await?;
            let models = entities::approval::Entity::find()
                .filter(entities::approval::Column::Decision.eq(Option::<String>::None))
                .all(&tx)
                .await?;
            let mut expired_ids = Vec::new();
            for model in models {
                if model
                    .expires_at_ms
                    .is_some_and(|expires| expires < mappers::to_i64(now_ms))
                {
                    let id = model.id.clone();
                    let mut active = model.into_active_model();
                    active.decision = ActiveValue::Set(Some(EXPIRED_DECISION.to_owned()));
                    active.update(&tx).await?;
                    expired_ids.push(id);
                }
            }
            tx.commit().await?;
            Ok(expired_ids)
        })
    }

    fn list_pending(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<ApprovalRecord>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let models = entities::approval::Entity::find()
                .filter(entities::approval::Column::SessionId.eq(&session_id))
                .filter(entities::approval::Column::Decision.eq(Option::<String>::None))
                .order_by_asc(entities::approval::Column::CreatedAtMs)
                .all(&db)
                .await?;
            Ok(models
                .into_iter()
                .map(mappers::approval_to_domain)
                .collect())
        })
    }
}
