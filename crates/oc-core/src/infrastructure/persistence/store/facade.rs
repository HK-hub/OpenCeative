//! Store 核心门面：构造、访问器以及项目、会话、controller 转发。

use std::path::Path;

use oc_protocol::{
    ControllerClaimResult, ControllerMutationResult, CreateSessionParams, Project, Session,
};

use crate::domain::error::StoreError;
use crate::domain::repositories::Repositories;

use super::super::database::SqliteDatabase;

/// 持久化组合门面：持有数据库句柄与仓储集合，方法只做转发。
///
/// 新代码应直接依赖 `Repositories` 中的仓储接口；门面仅用于 CLI 与
/// 旧测试的兼容入口。
#[derive(Clone)]
pub struct Store {
    pub(super) database: SqliteDatabase,
    pub(super) repositories: Repositories,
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
}
