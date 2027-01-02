//! 会话、项目、消息历史与事件查询的类型化方法。

use oc_protocol::{
    CreateSessionParams, HealthResult, ListEventsParams, ListEventsResult, MessageNode, Project,
    ProjectAddParams, ProjectListResult, Session, SessionArchiveParams, SessionArchiveResult,
    SessionBtwParams, SessionBtwResult, SessionCompactParams, SessionCompactResult,
    SessionCreateResult, SessionDeleteParams, SessionDeleteResult, SessionForkParams,
    SessionIdParams, SessionListResult, SessionMessagesResult, SessionShellCancelParams,
    SessionShellCancelResult, SessionShellParams, SessionShellResult, SessionSummary,
    SessionSummaryResult, SessionUpdateParams, SessionUpdateResult, methods,
};

use crate::client::CoreClient;
use crate::error::ClientError;

impl CoreClient {
    /// 调用 `runtime.health` 并返回健康快照。
    pub async fn health(&self) -> Result<HealthResult, ClientError> {
        self.call(methods::RUNTIME_HEALTH, &serde_json::json!({}))
            .await
    }

    /// 注册或复用已存在的本地项目目录。
    pub async fn add_project(&self, path: &str, name: &str) -> Result<Project, ClientError> {
        self.call(
            methods::PROJECT_ADD,
            &ProjectAddParams {
                path: path.to_owned(),
                name: name.to_owned(),
            },
        )
        .await
    }

    /// 列出全部已注册项目。
    pub async fn list_projects(&self) -> Result<Vec<Project>, ClientError> {
        let result: ProjectListResult = self.call(methods::PROJECT_LIST, &()).await?;
        Ok(result.projects)
    }

    /// 创建会话。
    pub async fn create_session(
        &self,
        params: CreateSessionParams,
    ) -> Result<Session, ClientError> {
        let result: SessionCreateResult = self.call(methods::SESSION_CREATE, &params).await?;
        Ok(result.session)
    }

    /// 读取单个会话。
    pub async fn get_session(&self, session_id: &str) -> Result<Session, ClientError> {
        self.call(
            methods::SESSION_GET,
            &SessionIdParams {
                session_id: session_id.to_owned(),
            },
        )
        .await
    }

    /// 列出全部会话。
    pub async fn list_sessions(&self) -> Result<Vec<Session>, ClientError> {
        let result: SessionListResult = self.call(methods::SESSION_LIST, &()).await?;
        Ok(result.sessions)
    }

    /// 返回处于归档状态的会话标识列表（未删除）。
    pub async fn list_archived_session_ids(&self) -> Result<Vec<String>, ClientError> {
        let result: SessionListResult = self.call(methods::SESSION_LIST, &()).await?;
        Ok(result.archived_session_ids)
    }

    /// 分叉会话。
    pub async fn fork_session(&self, params: SessionForkParams) -> Result<Session, ClientError> {
        let result: SessionCreateResult = self.call(methods::SESSION_FORK, &params).await?;
        Ok(result.session)
    }

    /// 更新会话标题、模式或 Agent Profile（需 controller 有效 epoch）。
    pub async fn update_session(
        &self,
        params: SessionUpdateParams,
    ) -> Result<Session, ClientError> {
        let result: SessionUpdateResult = self.call(methods::SESSION_UPDATE, &params).await?;
        Ok(result.session)
    }

    /// 归档或取消归档会话（需 controller 有效 epoch）。
    pub async fn archive_session(
        &self,
        params: SessionArchiveParams,
    ) -> Result<SessionArchiveResult, ClientError> {
        self.call(methods::SESSION_ARCHIVE, &params).await
    }

    /// 软删除会话（需 controller 有效 epoch）；保留审计事件。
    pub async fn delete_session(
        &self,
        params: SessionDeleteParams,
    ) -> Result<SessionDeleteResult, ClientError> {
        self.call(methods::SESSION_DELETE, &params).await
    }

    /// 读取会话活动时间线的持久化消息历史。
    pub async fn list_messages(&self, session_id: &str) -> Result<Vec<MessageNode>, ClientError> {
        let result: SessionMessagesResult = self
            .call(
                methods::SESSION_MESSAGES,
                &SessionIdParams {
                    session_id: session_id.to_owned(),
                },
            )
            .await?;
        Ok(result.messages)
    }

    /// 读取游标之后的持久事件页。
    pub async fn list_events(
        &self,
        session_id: &str,
        after_seq: u64,
        limit: Option<u32>,
    ) -> Result<ListEventsResult, ClientError> {
        self.call(
            methods::EVENT_LIST,
            &ListEventsParams {
                session_id: session_id.to_owned(),
                after_seq,
                limit,
            },
        )
        .await
    }

    /// 读取会话事件投影摘要（含 `last_event_seq`，用于事件订阅游标）。
    pub async fn session_summary(&self, session_id: &str) -> Result<SessionSummary, ClientError> {
        let result: SessionSummaryResult = self
            .call(
                methods::SESSION_SUMMARY,
                &SessionIdParams {
                    session_id: session_id.to_owned(),
                },
            )
            .await?;
        Ok(result.summary)
    }

    /// 手动触发会话上下文压缩。
    pub async fn compact_session(
        &self,
        session_id: &str,
        lease_epoch: u64,
        instructions: Option<String>,
    ) -> Result<SessionCompactResult, ClientError> {
        self.call(
            methods::SESSION_COMPACT,
            &SessionCompactParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
                instructions,
            },
        )
        .await
    }

    /// 执行一条用户显式 Shell 命令（需 controller 有效 epoch）。
    pub async fn execute_shell(
        &self,
        session_id: &str,
        lease_epoch: u64,
        shell_id: &str,
        command: &str,
    ) -> Result<SessionShellResult, ClientError> {
        self.call(
            methods::SESSION_SHELL,
            &SessionShellParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
                shell_id: shell_id.to_owned(),
                command: command.to_owned(),
            },
        )
        .await
    }

    /// 取消指定会话中运行中的用户 Shell 命令。
    pub async fn cancel_shell(
        &self,
        session_id: &str,
        lease_epoch: u64,
        shell_id: &str,
    ) -> Result<SessionShellCancelResult, ClientError> {
        self.call(
            methods::SESSION_SHELL_CANCEL,
            &SessionShellCancelParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
                shell_id: shell_id.to_owned(),
            },
        )
        .await
    }

    /// 基于当前会话上下文执行一次不写入历史的侧问。
    pub async fn ask_side_question(
        &self,
        session_id: &str,
        lease_epoch: u64,
        question: &str,
    ) -> Result<SessionBtwResult, ClientError> {
        self.call(
            methods::SESSION_BTW,
            &SessionBtwParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
                question: question.to_owned(),
            },
        )
        .await
    }
}
