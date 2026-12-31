//! Cron 调度运行时依赖集合：由组合根装配后注入调度器。

use std::sync::Arc;

use crate::domain::repositories::Repositories;
use crate::harness::session_runner::SessionRunner;

/// 定时任务触发 turn 所需的已装配端口集合。
#[derive(Clone)]
pub struct CronRuntime {
    /// 仓储集合。
    pub repositories: Repositories,
    /// 统一会话调度器（定时触发统一获取会话许可并执行注入 turn）。
    pub session_runner: Arc<dyn SessionRunner>,
}
