//! 默认子代理管理器：校验请求、创建子会话、装配子循环、后台登记与完成投递。
//!
//! - `prepare`：新建/续聊准备（Hook、worktree 隔离与子会话）；
//! - `run`：子循环装配、审批代理与事件发射；
//! - `foreground`：同步委派执行与 worktree 结算；
//! - `worktree`：临时 worktree 创建、续聊复用、回滚与保留策略；
//! - `background`：后台登记、运行、终态快照与完成回灌。

mod background;
mod context;
mod foreground;
mod prepare;
mod run;
mod support;
mod worktree;

use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::{Semaphore, watch};

use crate::harness::settings::SettingsProvider;

use super::model::SubagentModelResolver;
use super::ports::{SubagentFuture, SubagentManager};
use super::registry::SubagentRegistry;
use super::runtime::SubagentRuntime;
use super::state::{BackgroundState, wait_for_terminal};
use super::types::{
    SubagentError, SubagentLaunch, SubagentProfileInfo, SubagentRequest, SubagentResumeRequest,
    SubagentSnapshot,
};

/// 默认子代理管理器：内存后台登记 + 复用 `ReActAgent` 子循环。
#[derive(Clone)]
pub struct DefaultSubagentManager {
    pub(super) runtime: SubagentRuntime,
    pub(super) settings: Arc<dyn SettingsProvider>,
    pub(super) profiles: Arc<SubagentRegistry>,
    pub(super) model_resolver: Arc<dyn SubagentModelResolver>,
    pub(super) slots: Arc<Semaphore>,
    pub(super) state: Arc<Mutex<BackgroundState>>,
}

impl DefaultSubagentManager {
    /// 以运行时端口、设置与类型注册表创建管理器。
    pub fn new(
        runtime: SubagentRuntime,
        settings: Arc<dyn SettingsProvider>,
        profiles: Arc<SubagentRegistry>,
        model_resolver: Arc<dyn SubagentModelResolver>,
    ) -> Self {
        let slots = Arc::new(Semaphore::new(
            settings.snapshot().subagent.max_concurrent.max(1),
        ));
        Self {
            runtime,
            settings,
            profiles,
            model_resolver,
            slots,
            state: Arc::new(Mutex::new(BackgroundState::default())),
        }
    }

    pub(super) fn lock_state(&self) -> std::sync::MutexGuard<'_, BackgroundState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SubagentManager for DefaultSubagentManager {
    fn profiles(&self) -> Vec<SubagentProfileInfo> {
        self.profiles.infos()
    }

    fn spawn(
        &self,
        request: SubagentRequest,
        cancel: watch::Receiver<bool>,
    ) -> SubagentFuture<'_, Result<SubagentLaunch, SubagentError>> {
        Box::pin(async move {
            if request.run_in_background {
                let snapshot = self.start_background(request).await?;
                return Ok(SubagentLaunch::Started(snapshot));
            }
            let prepared = self.prepare_new(&request).await?;
            self.emit_started(&prepared, &request.description, false)
                .await?;
            let result = self.run_foreground(&prepared, &request, cancel).await;
            drop(prepared.permit);
            result.map(SubagentLaunch::Completed)
        })
    }

    fn resume(
        &self,
        request: SubagentResumeRequest,
        cancel: watch::Receiver<bool>,
    ) -> SubagentFuture<'_, Result<SubagentLaunch, SubagentError>> {
        Box::pin(async move {
            let (prepared, synthetic) = self.prepare_resume(&request).await?;
            if synthetic.run_in_background {
                let snapshot = self.start_background_prepared(prepared, synthetic).await?;
                return Ok(SubagentLaunch::Started(snapshot));
            }
            self.emit_started(&prepared, &synthetic.description, false)
                .await?;
            let result = self.run_foreground(&prepared, &synthetic, cancel).await;
            drop(prepared.permit);
            result.map(SubagentLaunch::Completed)
        })
    }

    fn list(&self, parent_session_id: &str) -> Vec<SubagentSnapshot> {
        self.lock_state().snapshots_of(parent_session_id)
    }

    fn wait(
        &self,
        parent_session_id: &str,
        session_ids: &[String],
        wait_ms: u64,
    ) -> SubagentFuture<'_, Result<Vec<SubagentSnapshot>, SubagentError>> {
        let state = Arc::clone(&self.state);
        let parent = parent_session_id.to_owned();
        let ids = session_ids.to_vec();
        Box::pin(async move { wait_for_terminal(&state, &parent, &ids, wait_ms).await })
    }

    fn kill(&self, parent_session_id: &str, session_id: &str) -> bool {
        self.lock_state()
            .request_kill(parent_session_id, session_id)
    }
}
