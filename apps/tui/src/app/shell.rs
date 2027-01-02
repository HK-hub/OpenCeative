//! 用户 Shell 模式状态：运行中命令与输出浮层。

use oc_protocol::{SessionShellResult, SessionShellStatus};

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::state::AppState;
use crate::i18n::Text;

/// 正在运行的用户 Shell。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingShell {
    /// 客户端生成的 Shell 标识。
    pub shell_id: String,
    /// 待执行命令。
    pub command: String,
}

/// Shell 输出浮层状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellOutputView {
    /// 已执行的命令。
    pub command: String,
    /// 最终状态。
    pub status: SessionShellStatus,
    /// 工具结果治理后的输出文本。
    pub output: String,
    /// 顶部滚动偏移。
    pub scroll: usize,
}

impl ShellOutputView {
    /// 由 RPC 结果创建输出浮层。
    pub fn new(command: String, result: SessionShellResult) -> Self {
        Self {
            command,
            status: result.status,
            output: result.output,
            scroll: 0,
        }
    }
}

/// 请求取消当前运行中的用户 Shell；无运行中 Shell 时返回 `None`。
pub fn cancel_active_shell(state: &mut AppState) -> Option<Vec<Effect>> {
    let pending = state.active_shell.clone()?;
    let Some(active) = state.active.as_ref() else {
        return Some(Vec::new());
    };
    let Some(lease_epoch) = active.lease_epoch() else {
        state.set_notice(Text::NoticeReadOnlyCancel);
        return Some(Vec::new());
    };
    Some(vec![Effect::Extra(EffectExt::ShellCancel {
        session_id: active.session.id.clone(),
        lease_epoch,
        shell_id: pending.shell_id,
    })])
}
