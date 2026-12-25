//! Agent run 预算端口与内存计数实现。
//!
//! 模型步数由纯状态机 `AgentRun` 强制；本模块负责工具调用数、token、
//! 输出 token、估算成本与墙钟时间，并在不可逆动作前执行硬限制检查。

mod memory;
mod port;
mod types;

pub use memory::InMemoryBudgetManager;
pub use port::BudgetManager;
pub use types::{
    BudgetExceeded, BudgetKind, BudgetLimits, BudgetSnapshot, BudgetUsage, BudgetUsageUpdate,
};
