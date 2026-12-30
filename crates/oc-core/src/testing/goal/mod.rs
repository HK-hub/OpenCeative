//! Goal 子系统白盒测试：纯规则（设置/状态/渲染/策略）与管理器 CAS 记账规则。
//!
//! - `support`：内存 `GoalRepository` 与请求夹具；
//! - `rules`：设置校验、状态解析、转义渲染与续跑策略；
//! - `manager`：创建/替换、blocked 门槛、记账暂停与恢复窗口。

mod manager;
mod rules;
mod support;
