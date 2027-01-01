//! 单一基线迁移：开发期滚动迭代、允许破坏性变更，不保留历史升级链。
//!
//! 所有表结构与配置种子在同一个事务内创建；正式稳定前只维护本基线，
//! 不再区分 v2/v3 等增量迁移。

mod background;
mod billing;
mod checkpoint;
mod config;
mod conversation;
mod core;
mod cron;
mod event_trigger;
mod goal;
mod inbox;
mod memory;
mod projection;
mod question;
mod run_state;
mod runtime;
mod runtime_lease;
mod session_log;
mod session_runner;
mod task;
mod team;
mod todo;
mod worktree;

use sea_orm::DatabaseTransaction;

use crate::domain::error::StoreError;

use super::seeds::{baseline_seeds, seed_configs};

pub(super) async fn migrate(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    core::create(tx).await?;
    conversation::create(tx).await?;
    session_log::create(tx).await?;
    question::create(tx).await?;
    projection::create(tx).await?;
    memory::create(tx).await?;
    billing::create(tx).await?;
    runtime::create(tx).await?;
    runtime_lease::create(tx).await?;
    session_runner::create(tx).await?;
    config::create(tx).await?;
    run_state::create(tx).await?;
    task::create(tx).await?;
    todo::create(tx).await?;
    goal::create(tx).await?;
    inbox::create(tx).await?;
    cron::create(tx).await?;
    event_trigger::create(tx).await?;
    team::create(tx).await?;
    worktree::create(tx).await?;
    background::create(tx).await?;
    checkpoint::create(tx).await?;
    seed_configs(tx, baseline_seeds()).await
}
