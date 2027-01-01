//! 审批组件：审批端口、绑定信息与跨连接审批代理。
//!
//! Driver 只依赖 [`ApprovalGateway`]；RPC 运行时使用 [`ApprovalBroker`]，
//! 审批请求绑定 `(session, run, tool_call, call_index, arguments_digest,
//! controller_epoch, expires_at_ms)`，由持有有效 controller 租约的连接
//! 通过 `approval.respond` 完成审批。

mod auto;
mod broker;
mod ports;
mod redirect;
mod types;
mod unattended;

pub use auto::AutoApprovalGateway;
pub use broker::ApprovalBroker;
pub use ports::ApprovalGateway;
pub use redirect::SessionApprovalProxy;
pub use types::{ApprovalError, ApprovalPrompt, ApprovalScope, DEFAULT_APPROVAL_TTL_MS};
pub use unattended::UnattendedApprovalGateway;
