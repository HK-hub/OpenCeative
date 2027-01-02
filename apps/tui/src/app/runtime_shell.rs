//! 用户 Shell 副作用执行：调用 `session.shell` / `session.shell.cancel`。

use oc_client::CoreClient;
use tokio::sync::mpsc;

use super::effect_extra::EffectExt;
use super::event::AppEvent;
use super::runtime_ops::fail;
use crate::i18n::Text;

/// 尝试执行用户 Shell 副作用；未命中返回原副作用。
pub async fn try_execute(
    client: CoreClient,
    ext: EffectExt,
    tx: mpsc::UnboundedSender<AppEvent>,
) -> Result<(), EffectExt> {
    match ext {
        EffectExt::ShellExecute {
            session_id,
            lease_epoch,
            shell_id,
            command,
        } => {
            match client
                .execute_shell(&session_id, lease_epoch, &shell_id, &command)
                .await
            {
                Ok(result) => {
                    let _ = tx.send(AppEvent::ShellFinished(result));
                }
                Err(error) => {
                    let _ = tx.send(AppEvent::ShellFailed {
                        shell_id,
                        message: error.to_string(),
                    });
                }
            }
            Ok(())
        }
        EffectExt::ShellCancel {
            session_id,
            lease_epoch,
            shell_id,
        } => {
            match client
                .cancel_shell(&session_id, lease_epoch, &shell_id)
                .await
            {
                Ok(result) => {
                    let _ = tx.send(AppEvent::ShellCancelAck {
                        shell_id,
                        cancel_requested: result.cancel_requested,
                    });
                }
                Err(error) => fail(&tx, Text::CtxShellCancel, error),
            }
            Ok(())
        }
        other => Err(other),
    }
}
