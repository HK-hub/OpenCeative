//! 任务板工具类别：`task_create` / `task_get` / `task_update` / `task_list` / `task_claim`。
//!
//! 五个工具共享同一 `TaskRepository` 端口，按类别集中在 `tools/tasks/` 下，
//! 每个具体工具独占一个文件（`create.rs` / `get.rs` / `update.rs` / `list.rs` / `claim.rs`）。

mod claim;
mod create;
mod delete;
mod get;
mod list;
mod update;

pub use claim::TaskClaimTool;
pub use create::TaskCreateTool;
pub use delete::TaskDeleteTool;
pub use get::TaskGetTool;
pub use list::TaskListTool;
pub use update::TaskUpdateTool;
