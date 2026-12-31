//! 外层策略总线：统一管理会话唤醒许可、外部注入 turn 与 Goal 续跑决策。
//!
//! 所有异步外层来源（Inbox/后台任务/子代理/团队/Cron/问题恢复）不再各自
//! 调用 `TurnRegistry::try_start` 与构造 loop，而是通过 [`OuterPolicyBus`]
//! 获取 [`SessionTurnPermit`] 并执行；Goal 续跑与 Inbox 优先让出策略集中在
//! [`continuation`] 中，保证外层调度只有一个决策入口与一套遥测。

mod bus;
mod continuation;

pub use bus::{OuterPolicyBus, SessionTurnPermit, WakeSource};
pub(super) use continuation::next_goal_prompt;
