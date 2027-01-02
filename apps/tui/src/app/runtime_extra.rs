//! 扩展副作用执行器：把 `EffectExt` 翻译为类型化 RPC 并回送 `AppEvent`。

use oc_client::CoreClient;
use oc_protocol::{SessionForkBoundary, SessionForkParams, SessionForkWorkspace, config_keys};
use tokio::sync::mpsc;

use super::effect_extra::EffectExt;
use super::event::AppEvent;
use super::runtime_ops::{fail, load_catalog, load_inbox, load_rules, reload_panels};
use crate::i18n::{LocalizedText, Text};

/// 执行一个扩展副作用（终端/附件类先交给 `runtime_terminal`）。
pub async fn execute(client: CoreClient, ext: EffectExt, tx: mpsc::UnboundedSender<AppEvent>) {
    let ext = match super::runtime_terminal::try_execute(client.clone(), ext, tx.clone()).await {
        Ok(()) => return,
        Err(ext) => ext,
    };
    let ext = match super::runtime_t4::try_execute(client.clone(), ext, tx.clone()).await {
        Ok(()) => return,
        Err(ext) => ext,
    };
    let ext = match super::runtime_shell::try_execute(client.clone(), ext, tx.clone()).await {
        Ok(()) => return,
        Err(ext) => ext,
    };
    let ext = match super::runtime_side_question::try_execute(client.clone(), ext, tx.clone()).await
    {
        Ok(()) => return,
        Err(ext) => ext,
    };
    match ext {
        EffectExt::LoadInbox(session_id) => load_inbox(&client, &session_id, &tx).await,
        EffectExt::InboxEdit {
            session_id,
            lease_epoch,
            item_id,
            content,
            attachments,
        } => {
            match client
                .edit_inbox(&session_id, lease_epoch, &item_id, content, attachments)
                .await
            {
                Ok(_) => load_inbox(&client, &session_id, &tx).await,
                Err(error) => fail(&tx, Text::CtxInboxEdit, error),
            }
        }
        EffectExt::InboxCancel {
            session_id,
            lease_epoch,
            item_id,
        } => match client
            .cancel_inbox(&session_id, lease_epoch, &item_id)
            .await
        {
            Ok(_) => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                    Text::NoticeInboxCancelled,
                )));
                load_inbox(&client, &session_id, &tx).await;
            }
            Err(error) => fail(&tx, Text::CtxInboxCancel, error),
        },
        EffectExt::InboxSteer {
            session_id,
            lease_epoch,
            item_id,
        } => match client.steer_inbox(&session_id, lease_epoch, &item_id).await {
            Ok(_) => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                    Text::NoticeInboxSteered,
                )));
                load_inbox(&client, &session_id, &tx).await;
            }
            Err(error) => fail(&tx, Text::CtxInboxSteer, error),
        },
        EffectExt::InboxSendNow {
            session_id,
            lease_epoch,
            item_id,
        } => match client
            .send_now_inbox(&session_id, lease_epoch, &item_id)
            .await
        {
            Ok(_) => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                    Text::NoticeInboxSentNow,
                )));
                load_inbox(&client, &session_id, &tx).await;
            }
            Err(error) => fail(&tx, Text::CtxInboxSendNow, error),
        },
        EffectExt::InboxReorder {
            session_id,
            lease_epoch,
            item_ids,
        } => match client
            .reorder_inbox(&session_id, lease_epoch, item_ids)
            .await
        {
            Ok(_) => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                    Text::NoticeInboxReordered,
                )));
                load_inbox(&client, &session_id, &tx).await;
            }
            Err(error) => fail(&tx, Text::CtxInboxReorder, error),
        },
        EffectExt::InboxResume {
            session_id,
            lease_epoch,
        } => match client.resume_inbox(&session_id, lease_epoch).await {
            Ok(_) => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                    Text::NoticeInboxResumed,
                )));
                load_inbox(&client, &session_id, &tx).await;
            }
            Err(error) => fail(&tx, Text::CtxInboxResume, error),
        },
        EffectExt::LoadCheckpoints(session_id) => {
            match client.list_checkpoints(&session_id).await {
                Ok(list) => {
                    let _ = tx.send(AppEvent::CheckpointsLoaded(list));
                }
                Err(error) => fail(&tx, Text::CtxLoadCheckpoints, error),
            }
        }
        EffectExt::PreviewCheckpoint {
            session_id,
            checkpoint_id,
        } => match client.preview_checkpoint(&session_id, &checkpoint_id).await {
            Ok(preview) => {
                let _ = tx.send(AppEvent::CheckpointPreviewed(Box::new(preview)));
            }
            Err(error) => fail(&tx, Text::CtxPreviewCheckpoint, error),
        },
        EffectExt::RestoreCheckpoint {
            session_id,
            lease_epoch,
            checkpoint_id,
            restore_conversation,
            restore_workspace,
            restore_todos,
        } => {
            match client
                .restore_checkpoint(
                    &session_id,
                    lease_epoch,
                    &checkpoint_id,
                    restore_conversation,
                    restore_workspace,
                    restore_todos,
                )
                .await
            {
                Ok(result) => {
                    let _ = tx.send(AppEvent::CheckpointRestored(Box::new(result)));
                }
                Err(error) => fail(&tx, Text::CtxRestoreCheckpoint, error),
            }
        }
        EffectExt::CreateCheckpoint {
            session_id,
            lease_epoch,
            label,
        } => match client
            .create_checkpoint(&session_id, lease_epoch, label)
            .await
        {
            Ok(_) => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                    Text::NoticeCheckpointCreated,
                )));
                if let Ok(list) = client.list_checkpoints(&session_id).await {
                    let _ = tx.send(AppEvent::CheckpointsLoaded(list));
                }
            }
            Err(error) => fail(&tx, Text::CtxCreateCheckpoint, error),
        },
        EffectExt::ForkSession {
            session_id,
            lease_epoch,
            title,
        } => {
            let params = SessionForkParams {
                source_session_id: session_id,
                client_id: client.client_id().to_owned(),
                lease_epoch,
                title,
                boundary: SessionForkBoundary::End,
                mode: None,
                agent_profile: None,
                cwd: None,
                model: None,
                permission_mode: None,
                workspace: SessionForkWorkspace::Inherit,
            };
            match client.fork_session(params).await {
                Ok(session) => {
                    let _ = tx.send(AppEvent::SessionForked(session));
                }
                Err(error) => fail(&tx, Text::CtxForkSession, error),
            }
        }
        EffectExt::LoadPanels(session_id) => reload_panels(&client, &session_id, &tx, true).await,
        EffectExt::LoadCatalog { session_id } => load_catalog(&client, &session_id, &tx).await,
        EffectExt::GoalSet {
            session_id,
            lease_epoch,
            objective,
        } => match client.set_goal(&session_id, lease_epoch, objective).await {
            Ok(_) => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                    Text::NoticeGoalUpdated,
                )));
                reload_panels(&client, &session_id, &tx, false).await;
            }
            Err(error) => fail(&tx, Text::CtxGoal, error),
        },
        EffectExt::GoalPause {
            session_id,
            lease_epoch,
        } => match client.pause_goal(&session_id, lease_epoch).await {
            Ok(_) => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(Text::NoticeGoalPaused)));
                reload_panels(&client, &session_id, &tx, false).await;
            }
            Err(error) => fail(&tx, Text::CtxGoal, error),
        },
        EffectExt::GoalResume {
            session_id,
            lease_epoch,
        } => match client.resume_goal(&session_id, lease_epoch).await {
            Ok(_) => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                    Text::NoticeGoalResumed,
                )));
                reload_panels(&client, &session_id, &tx, false).await;
            }
            Err(error) => fail(&tx, Text::CtxGoal, error),
        },
        EffectExt::GoalClear {
            session_id,
            lease_epoch,
        } => match client.clear_goal(&session_id, lease_epoch).await {
            Ok(_) => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                    Text::NoticeGoalCleared,
                )));
                reload_panels(&client, &session_id, &tx, false).await;
            }
            Err(error) => fail(&tx, Text::CtxGoal, error),
        },
        EffectExt::TaskDelete {
            session_id,
            task_id,
        } => match client.delete_task(&session_id, &task_id).await {
            Ok(_) => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                    Text::NoticeTaskDeleted,
                )));
                reload_panels(&client, &session_id, &tx, false).await;
            }
            Err(error) => fail(&tx, Text::CtxTaskDelete, error),
        },
        EffectExt::CronPause {
            session_id,
            schedule_id,
        } => match client.pause_cron(&session_id, &schedule_id).await {
            Ok(_) => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                    Text::NoticeCronUpdated,
                )));
                reload_panels(&client, &session_id, &tx, false).await;
            }
            Err(error) => fail(&tx, Text::CtxCronControl, error),
        },
        EffectExt::CronResume {
            session_id,
            schedule_id,
        } => match client.resume_cron(&session_id, &schedule_id).await {
            Ok(_) => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                    Text::NoticeCronUpdated,
                )));
                reload_panels(&client, &session_id, &tx, false).await;
            }
            Err(error) => fail(&tx, Text::CtxCronControl, error),
        },
        EffectExt::CronRunNow {
            session_id,
            lease_epoch,
            schedule_id,
        } => match client
            .run_cron_now(&session_id, lease_epoch, &schedule_id)
            .await
        {
            Ok(_) => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                    Text::NoticeCronUpdated,
                )));
                reload_panels(&client, &session_id, &tx, false).await;
            }
            Err(error) => fail(&tx, Text::CtxCronControl, error),
        },
        EffectExt::CronDelete {
            session_id,
            schedule_id,
        } => match client.delete_cron(&session_id, &schedule_id).await {
            Ok(_) => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                    Text::NoticeCronDeleted,
                )));
                reload_panels(&client, &session_id, &tx, false).await;
            }
            Err(error) => fail(&tx, Text::CtxCronControl, error),
        },
        EffectExt::BackgroundKill { task_id } => match client.kill_background(&task_id).await {
            Ok(_) => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                    Text::NoticeBackgroundKilled,
                )));
            }
            Err(error) => fail(&tx, Text::CtxBackgroundKill, error),
        },
        EffectExt::BackgroundOutput { task_id, offset } => {
            match client.background_output(&task_id, offset).await {
                Ok(result) => {
                    let _ = tx.send(AppEvent::BackgroundOutputLoaded {
                        task_id,
                        content: result.content,
                        next_offset: result.next_offset,
                        lost_prefix: result.lost_prefix,
                    });
                }
                Err(error) => fail(&tx, Text::CtxBackgroundOutput, error),
            }
        }
        EffectExt::LoadPermissionRules { session_id } => {
            load_rules(&client, &session_id, &tx).await;
        }
        EffectExt::SavePermissionRules { session_id, rules } => {
            match client
                .set_session_config(&session_id, config_keys::PERMISSION_RULES, rules.clone())
                .await
            {
                Ok(_) => {
                    let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                        Text::NoticeRuleDeleted,
                    )));
                    let _ = tx.send(AppEvent::ConfigApplied {
                        key: config_keys::PERMISSION_RULES.to_owned(),
                        value: rules,
                    });
                }
                Err(error) => fail(&tx, Text::CtxSaveRules, error),
            }
        }
        EffectExt::LoadConfigDefinitions => match client.list_config(None).await {
            Ok(definitions) => {
                let _ = tx.send(AppEvent::ConfigDefinitionsLoaded(definitions));
            }
            Err(error) => fail(&tx, Text::CtxLoadConfig, error),
        },
        EffectExt::LoadConfigValue { key, session_id } => {
            match client.get_config(&key, session_id.as_deref()).await {
                Ok(resolved) => {
                    let _ = tx.send(AppEvent::ConfigValueLoaded {
                        key,
                        value: resolved.value,
                    });
                }
                Err(error) => fail(&tx, Text::CtxLoadConfig, error),
            }
        }
        EffectExt::SaveUserConfig { key, value } => {
            match client.set_user_config(&key, value.clone()).await {
                Ok(_) => {
                    let _ = tx.send(AppEvent::ConfigApplied { key, value });
                }
                Err(error) => fail(&tx, Text::CtxSaveConfig, error),
            }
        }
        EffectExt::SaveSettings(_) => {}
        EffectExt::CopyText(_) | EffectExt::Notify { .. } => {}
        // 终端与附件类副作用已在函数开头由 runtime_terminal 处理。
        _ => {}
    }
}
