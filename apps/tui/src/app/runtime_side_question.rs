//! `/btw` 侧问副作用执行。

use oc_client::CoreClient;
use tokio::sync::mpsc;

use super::effect_extra::EffectExt;
use super::event::AppEvent;

/// 尝试执行侧问副作用；未命中返回原副作用。
pub async fn try_execute(
    client: CoreClient,
    ext: EffectExt,
    tx: mpsc::UnboundedSender<AppEvent>,
) -> Result<(), EffectExt> {
    match ext {
        EffectExt::SideQuestion {
            session_id,
            lease_epoch,
            question,
        } => {
            let answer = client
                .ask_side_question(&session_id, lease_epoch, &question)
                .await
                .map(|result| result.answer)
                .map_err(|error| error.to_string());
            let _ = tx.send(AppEvent::SideQuestionLoaded { question, answer });
            Ok(())
        }
        other => Err(other),
    }
}
