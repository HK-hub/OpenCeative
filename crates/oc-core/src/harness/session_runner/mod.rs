//! 统一会话调度：`SessionRunner` 是唯一 turn 许可与唤醒入口。
//!
//! - `ports`：端口、唤醒来源与恢复报告契约；
//! - `permit`：持有 `TurnRegistry` 许可的单次 turn 执行；
//! - `runner`：每会话 worker、doorbell kick 与启动恢复；
//! - `drain`：Inbox/Injected 唤醒的 drain 决策与 busy 语义。

mod drain;
mod permit;
mod ports;
mod runner;

pub use permit::SessionTurnPermit;
pub use ports::{SessionRecoveryReport, SessionRunner, SessionRunnerFuture};
pub use runner::{DefaultSessionRunner, SessionRunnerDeps};
