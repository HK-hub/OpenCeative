//! Cron 调度运行时依赖集合：由组合根装配后注入调度器。

use std::sync::Arc;

use crate::domain::repositories::Repositories;
use crate::harness::driver::{AgentLoopFactory, TurnRegistry};

/// 定时任务触发 turn 所需的已装配端口集合。
#[derive(Clone)]
pub struct CronRuntime {
    /// 仓储集合。
    pub repositories: Repositories,
    /// 每会话单活 turn 登记表。
    pub turns: Arc<TurnRegistry>,
    /// 统一 Loop 工厂（定时触发与普通 turn 共用运行时/执行器/策略/Hooks）。
    pub loop_factory: Arc<AgentLoopFactory>,
}
