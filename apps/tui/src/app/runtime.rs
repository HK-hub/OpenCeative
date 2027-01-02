//! 异步副作用执行器：RPC 调用、事件流订阅、Core 生命周期托管。

use oc_client::CoreClient;
use oc_protocol::{
    CreateSessionParams, InboxDelivery, SessionArchiveParams, SessionDeleteParams,
    SessionUpdateParams,
};
use tokio::sync::{mpsc, watch};

use super::event::{AppEvent, Effect};
use super::stream::{fail, load_session, respond_approval, respond_question};
use crate::i18n::{LocalizedText, Text};

/// 运行时状态：Core 客户端与当前订阅会话。
pub struct Runtime {
    client: Option<CoreClient>,
    subscription: watch::Sender<String>,
}

impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}

impl Runtime {
    /// 创建运行时。
    pub fn new() -> Self {
        let (subscription, _) = watch::channel(String::new());
        Self {
            client: None,
            subscription,
        }
    }

    /// 挂载已连接的 Core 客户端。
    pub fn set_client(&mut self, client: CoreClient) {
        self.client = Some(client);
    }

    /// 当前 Core 客户端（用于退出清理）。
    pub fn client(&self) -> Option<&CoreClient> {
        self.client.as_ref()
    }

    /// 派发一个副作用。
    pub fn spawn(&self, effect: Effect, tx: mpsc::UnboundedSender<AppEvent>) {
        if matches!(effect, Effect::Shutdown) {
            return;
        }
        let Some(client) = self.client.clone() else {
            let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                Text::NoticeNotConnected,
            )));
            return;
        };
        let subscription = self.subscription.clone();
        tokio::spawn(async move {
            execute(client, effect, tx, subscription).await;
        });
    }
}

async fn execute(
    client: CoreClient,
    effect: Effect,
    tx: mpsc::UnboundedSender<AppEvent>,
    subscription: watch::Sender<String>,
) {
    match effect {
        Effect::LoadProjects => match client.list_projects().await {
            Ok(projects) => {
                let _ = tx.send(AppEvent::ProjectsLoaded(projects));
            }
            Err(error) => fail(&tx, Text::CtxLoadProjects, error),
        },
        Effect::AddProject { path, name } => match client.add_project(&path, &name).await {
            Ok(_) => match client.list_projects().await {
                Ok(projects) => {
                    let _ = tx.send(AppEvent::ProjectsLoaded(projects));
                }
                Err(error) => fail(&tx, Text::CtxLoadProjects, error),
            },
            Err(error) => fail(&tx, Text::CtxAddProject, error),
        },
        Effect::LoadSessions => match client.list_sessions().await {
            Ok(sessions) => {
                let archived = client.list_archived_session_ids().await.unwrap_or_default();
                let _ = tx.send(AppEvent::SessionsLoaded { sessions, archived });
            }
            Err(error) => fail(&tx, Text::CtxLoadSessions, error),
        },
        Effect::CreateSession {
            project_id,
            title,
            mode,
            additional_dirs,
        } => {
            let params = CreateSessionParams {
                project_id,
                title,
                mode: Some(mode),
                agent_profile: None,
                cwd: None,
                additional_dirs,
                worktree: None,
            };
            match client.create_session(params).await {
                Ok(_) => match client.list_sessions().await {
                    Ok(sessions) => {
                        let archived = client.list_archived_session_ids().await.unwrap_or_default();
                        let _ = tx.send(AppEvent::SessionsLoaded { sessions, archived });
                    }
                    Err(error) => fail(&tx, Text::CtxLoadSessions, error),
                },
                Err(error) => fail(&tx, Text::CtxCreateSession, error),
            }
        }
        Effect::OpenSession {
            session_id,
            after_seq,
        } => load_session(&client, &session_id, after_seq, &tx, &subscription).await,
        Effect::ResyncSession(session_id) => {
            load_session(&client, &session_id, 0, &tx, &subscription).await;
        }
        Effect::ClaimController(session_id) => {
            let result = client
                .ensure_controller(&session_id)
                .await
                .map_err(|error| error.to_string());
            let _ = tx.send(AppEvent::ControllerChecked { session_id, result });
        }
        Effect::TakeoverController {
            session_id,
            controller,
        } => match client.takeover_controller(&session_id, &controller).await {
            Ok(result) => {
                if let Some(current) = result.controller {
                    let _ = tx.send(AppEvent::ControllerTakenOver {
                        session_id,
                        lease_epoch: current.lease_epoch,
                    });
                }
            }
            Err(error) => fail(&tx, Text::CtxTakeover, error),
        },
        Effect::ReleaseController {
            session_id,
            lease_epoch,
        } => {
            let _ = client.release_controller(&session_id, lease_epoch).await;
        }
        Effect::SubmitTurn {
            session_id,
            lease_epoch,
            prompt,
            attachments,
        } => {
            if let Err(error) = client
                .submit_turn(&session_id, lease_epoch, prompt, attachments)
                .await
            {
                fail(&tx, Text::CtxSubmitTurn, error);
            }
        }
        Effect::EnqueueInbox {
            session_id,
            lease_epoch,
            prompt,
            attachments,
        } => {
            match client
                .enqueue_inbox(
                    &session_id,
                    lease_epoch,
                    prompt,
                    attachments,
                    InboxDelivery::Queue,
                    None,
                )
                .await
            {
                Ok(_) => {
                    let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                        Text::NoticeMessageQueued,
                    )));
                }
                Err(error) => fail(&tx, Text::CtxEnqueue, error),
            }
        }
        Effect::CancelTurn {
            session_id,
            lease_epoch,
        } => match client.cancel_turn(&session_id, lease_epoch).await {
            Ok(result) if result.cancel_requested => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                    Text::NoticeCancelRequested,
                )));
            }
            Ok(_) => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                    Text::NoticeNoRunningTurn,
                )));
            }
            Err(error) => fail(&tx, Text::CtxCancelTurn, error),
        },
        Effect::RespondApproval {
            session_id,
            approval_id,
            lease_epoch,
            decision,
        } => {
            respond_approval(
                &client,
                &session_id,
                &approval_id,
                lease_epoch,
                decision,
                &tx,
            )
            .await;
        }
        Effect::RespondQuestion {
            session_id,
            question_id,
            lease_epoch,
            answers,
            supplement,
        } => {
            respond_question(
                &client,
                &session_id,
                &question_id,
                lease_epoch,
                answers,
                supplement,
                &tx,
            )
            .await;
        }
        Effect::UpdateSession {
            session_id,
            lease_epoch,
            title,
            mode,
            agent_profile,
            clear_agent_profile,
            cwd,
            additional_dirs,
        } => {
            let params = SessionUpdateParams {
                session_id,
                client_id: client.client_id().to_owned(),
                lease_epoch,
                title,
                mode,
                agent_profile,
                clear_agent_profile,
                cwd,
                additional_dirs,
            };
            match client.update_session(params).await {
                Ok(session) => {
                    let _ = tx.send(AppEvent::SessionUpdated(session));
                }
                Err(error) => fail(&tx, Text::CtxUpdateSession, error),
            }
        }
        Effect::ArchiveSession {
            session_id,
            lease_epoch,
            archived,
        } => {
            let params = SessionArchiveParams {
                session_id: session_id.clone(),
                client_id: client.client_id().to_owned(),
                lease_epoch,
                archived,
            };
            match client.archive_session(params).await {
                Ok(_) => {
                    let _ = tx.send(AppEvent::SessionArchived {
                        session_id,
                        archived,
                    });
                }
                Err(error) => fail(&tx, Text::CtxUpdateSession, error),
            }
        }
        Effect::DeleteSession {
            session_id,
            lease_epoch,
        } => {
            let params = SessionDeleteParams {
                session_id: session_id.clone(),
                client_id: client.client_id().to_owned(),
                lease_epoch,
            };
            match client.delete_session(params).await {
                Ok(_) => {
                    let _ = tx.send(AppEvent::SessionDeleted(session_id));
                }
                Err(error) => fail(&tx, Text::CtxUpdateSession, error),
            }
        }
        Effect::SetSessionConfig {
            session_id,
            key,
            value,
        } => match client
            .set_session_config(&session_id, &key, value.clone())
            .await
        {
            Ok(_) => {
                let _ = tx.send(AppEvent::ConfigApplied { key, value });
            }
            Err(error) => fail(&tx, Text::CtxSetConfig, error),
        },
        Effect::UnsetSessionConfig { session_id, key } => {
            match client.unset_config(&key, "session", &session_id).await {
                Ok(_) => {
                    let _ = tx.send(AppEvent::ConfigApplied {
                        key,
                        value: serde_json::Value::Null,
                    });
                }
                Err(error) => fail(&tx, Text::CtxSetConfig, error),
            }
        }
        Effect::CompactSession {
            session_id,
            lease_epoch,
        } => match client.compact_session(&session_id, lease_epoch, None).await {
            Ok(result) if result.compacted => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(Text::NoticeCompacted)));
            }
            Ok(_) => {
                let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                    Text::NoticeNothingToCompact,
                )));
            }
            Err(error) => fail(&tx, Text::CtxCompact, error),
        },
        Effect::RefreshApprovals(session_id) => match client.list_approvals(&session_id).await {
            Ok(mut approvals) => {
                approvals.retain(|approval| approval.decision.is_none());
                let _ = tx.send(AppEvent::ApprovalsLoaded(approvals));
            }
            Err(error) => fail(&tx, Text::CtxRefreshApprovals, error),
        },
        Effect::RefreshQuestions(session_id) => match client.list_questions(&session_id).await {
            Ok(questions) => {
                let _ = tx.send(AppEvent::QuestionsLoaded(questions));
            }
            Err(error) => fail(&tx, Text::CtxRefreshQuestions, error),
        },
        Effect::LoadModels => match client.list_models(false).await {
            Ok(models) => {
                let _ = tx.send(AppEvent::ModelsLoaded(models));
            }
            Err(error) => fail(&tx, Text::CtxLoadModels, error),
        },
        Effect::LoadModes => match client.list_modes().await {
            Ok(modes) => {
                let _ = tx.send(AppEvent::ModesLoaded(modes));
            }
            Err(error) => fail(&tx, Text::CtxLoadModes, error),
        },
        Effect::LoadAgents => match client.list_agents().await {
            Ok(agents) => {
                let _ = tx.send(AppEvent::AgentsLoaded(agents));
            }
            Err(error) => fail(&tx, Text::CtxLoadAgents, error),
        },
        Effect::LoadSkills(project_id) => match client.list_skills(&project_id).await {
            Ok(skills) => {
                let _ = tx.send(AppEvent::SkillsLoaded(skills));
            }
            Err(error) => fail(&tx, Text::CtxLoadSkills, error),
        },
        Effect::LoadCost(session_id) => {
            if let Ok(cost) = client.runtime_cost(session_id.as_deref()).await {
                let _ = tx.send(AppEvent::CostLoaded(cost));
            }
        }
        Effect::SearchFiles { session_id, query } => {
            match client.search_files(&session_id, &query, Some(20)).await {
                Ok(files) => {
                    let _ = tx.send(AppEvent::FilesSearched(files));
                }
                Err(error) => fail(&tx, Text::CtxSearchFiles, error),
            }
        }
        Effect::PrepareStopSessionTasks { session_id } => {
            super::runtime_stop::prepare(&client, &session_id, &tx).await;
        }
        Effect::Shutdown => {}
        Effect::Extra(ext) => super::runtime_extra::execute(client, ext, tx).await,
    }
}
