//! T4/T5 副作用执行器：目录浏览、权限解释、回溯分叉、导出、差异与运行诊断。
//!
//! 与 `runtime_extra` 分离的原因：这些副作用都是「一次性拉取 + 只读展示」或
//! 「本地文件写入」，与 Inbox/终端等有状态副作用的生命周期不同。

use oc_client::CoreClient;
use oc_protocol::{
    PromptPreviewParams, SessionForkBoundary, SessionForkParams, SessionForkWorkspace, config_keys,
};
use tokio::sync::mpsc;

use super::effect_extra::EffectExt;
use super::event::AppEvent;
use super::modal::{ContextView, HookEntry};
use super::runtime_ops::fail;
use crate::i18n::{LocalizedText, Text};

/// 尝试执行 T4 副作用；未命中时把副作用原样返回给上层执行器。
pub async fn try_execute(
    client: CoreClient,
    ext: EffectExt,
    tx: mpsc::UnboundedSender<AppEvent>,
) -> Result<(), EffectExt> {
    match ext {
        EffectExt::LoadPrompts => {
            match client.list_prompts().await {
                Ok(templates) => {
                    let _ = tx.send(AppEvent::PromptsLoaded(templates));
                }
                Err(error) => fail(&tx, Text::CtxLoadPrompts, error),
            }
            Ok(())
        }
        EffectExt::PreviewPrompt {
            template_id,
            workspace,
            mode,
        } => {
            let params = PromptPreviewParams {
                template_id,
                workspace,
                identity: None,
                mode: Some(mode),
            };
            match client.preview_prompt(params).await {
                Ok(result) => {
                    let _ = tx.send(AppEvent::CatalogDetail {
                        title: Text::CatalogPromptRendered,
                        lines: result.rendered.lines().map(str::to_owned).collect(),
                    });
                }
                Err(error) => fail(&tx, Text::CtxPreviewPrompt, error),
            }
            Ok(())
        }
        EffectExt::LoadSkillBody { project_id, name } => {
            match client.load_skill(&project_id, &name).await {
                Ok(result) => {
                    let mut lines = vec![format!("# {}", result.skill.name)];
                    lines.extend(result.body.lines().map(str::to_owned));
                    if !result.references.is_empty() {
                        lines.push(String::new());
                        lines.push(format!("references: {}", result.references.join(", ")));
                    }
                    if !result.scripts.is_empty() {
                        lines.push(format!("scripts: {}", result.scripts.join(", ")));
                    }
                    let _ = tx.send(AppEvent::CatalogDetail {
                        title: Text::CatalogSkillBody,
                        lines,
                    });
                }
                Err(error) => fail(&tx, Text::CtxLoadSkill, error),
            }
            Ok(())
        }
        EffectExt::DeleteMemory { id } => {
            match client.delete_memory(&id).await {
                Ok(_) => {
                    let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                        Text::NoticeMemoryDeleted,
                    )));
                }
                Err(error) => fail(&tx, Text::CtxDeleteMemory, error),
            }
            Ok(())
        }
        EffectExt::DeleteTrigger {
            session_id,
            trigger_id,
        } => {
            match client.delete_event_trigger(&session_id, &trigger_id).await {
                Ok(_) => {
                    let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                        Text::NoticeTriggerDeleted,
                    )));
                }
                Err(error) => fail(&tx, Text::CtxDeleteTrigger, error),
            }
            Ok(())
        }
        EffectExt::LoadMcpElicitations => {
            match client.list_mcp_elicitations().await {
                Ok(pending) => {
                    let _ = tx.send(AppEvent::McpElicitationsLoaded(pending));
                }
                Err(error) => fail(&tx, Text::CtxLoadMcp, error),
            }
            Ok(())
        }
        EffectExt::RespondMcp { id, action } => {
            match client.respond_mcp_elicitation(&id, action, None).await {
                Ok(_) => {
                    let _ = tx.send(AppEvent::Notice(LocalizedText::new(
                        Text::NoticeMcpResponded,
                    )));
                    if let Ok(pending) = client.list_mcp_elicitations().await {
                        let _ = tx.send(AppEvent::McpElicitationsLoaded(pending));
                    }
                }
                Err(error) => fail(&tx, Text::CtxRespondMcp, error),
            }
            Ok(())
        }
        EffectExt::ExplainTool {
            session_id,
            tool_name,
        } => {
            match client
                .explain_permission(&session_id, &tool_name, serde_json::json!({}))
                .await
            {
                Ok(result) => {
                    let _ = tx.send(AppEvent::CatalogDetail {
                        title: Text::CatalogToolExplain,
                        lines: explain_lines(&tool_name, &result),
                    });
                }
                Err(error) => fail(&tx, Text::CtxExplainPermission, error),
            }
            Ok(())
        }
        EffectExt::ExplainApproval {
            session_id,
            approval_id,
            tool_name,
            arguments,
        } => {
            let parsed = serde_json::from_str(&arguments).unwrap_or(serde_json::Value::Null);
            match client
                .explain_permission(&session_id, &tool_name, parsed)
                .await
            {
                Ok(result) => {
                    let _ = tx.send(AppEvent::ApprovalExplained {
                        approval_id,
                        explain: explain_lines(&tool_name, &result).join(" · "),
                    });
                }
                Err(error) => fail(&tx, Text::CtxExplainPermission, error),
            }
            Ok(())
        }
        EffectExt::ForkAtMessage {
            session_id,
            lease_epoch,
            message_id,
            restore_files,
        } => {
            let params = SessionForkParams {
                source_session_id: session_id,
                client_id: client.client_id().to_owned(),
                lease_epoch,
                title: None,
                boundary: SessionForkBoundary::BeforeMessage { message_id },
                mode: None,
                agent_profile: None,
                cwd: None,
                model: None,
                permission_mode: None,
                workspace: SessionForkWorkspace::Inherit,
            };
            match client.fork_session(params).await {
                Ok(session) => {
                    let _ = tx.send(AppEvent::BacktrackForked {
                        session,
                        restore_files,
                    });
                }
                Err(error) => fail(&tx, Text::CtxForkSession, error),
            }
            Ok(())
        }
        EffectExt::ExportFile { path, content } => {
            let notice_path = path.clone();
            // 导出是阻塞文件 IO，必须移到阻塞线程池，避免卡住 Tokio 工作线程。
            match tokio::task::spawn_blocking(move || write_export(&path, &content)).await {
                Ok(Ok(())) => {
                    let _ = tx.send(AppEvent::Notice(LocalizedText::with_literal(
                        Text::NoticeExported,
                        notice_path,
                    )));
                }
                Ok(Err(error)) => fail(&tx, Text::CtxExport, error),
                Err(error) => fail(&tx, Text::CtxExport, error),
            }
            Ok(())
        }
        EffectExt::LoadGitDiff { session_id, path } => {
            match client.git_diff(&session_id, path.as_deref()).await {
                Ok(result) => {
                    let _ = tx.send(AppEvent::GitDiffLoaded(result));
                }
                Err(error) => fail(&tx, Text::CtxLoadInfo, error),
            }
            Ok(())
        }
        EffectExt::LoadHealth => {
            match client.health().await {
                Ok(health) => {
                    let _ = tx.send(AppEvent::HealthLoaded(health));
                }
                Err(error) => fail(&tx, Text::CtxLoadInfo, error),
            }
            Ok(())
        }
        EffectExt::LoadUsage { session_id } => {
            match client.runtime_cost(session_id.as_deref()).await {
                Ok(usage) => {
                    let _ = tx.send(AppEvent::UsageLoaded(usage));
                }
                Err(error) => fail(&tx, Text::CtxLoadInfo, error),
            }
            Ok(())
        }
        EffectExt::LoadContext { session_id } => {
            match load_context(&client, &session_id, &tx).await {
                Ok(()) => {}
                Err(error) => fail(&tx, Text::CtxLoadInfo, error),
            }
            Ok(())
        }
        EffectExt::LoadHooks { session_id } => {
            match load_hooks(&client, session_id.as_deref()).await {
                Ok(entries) => {
                    let _ = tx.send(AppEvent::HooksLoaded(entries));
                }
                Err(error) => fail(&tx, Text::CtxLoadInfo, error),
            }
            Ok(())
        }
        EffectExt::LoadTeam { session_id } => {
            match client.team_roster(&session_id).await {
                Ok(roster) => {
                    let _ = tx.send(AppEvent::TeamLoaded(roster.members));
                }
                Err(error) => fail(&tx, Text::CtxLoadInfo, error),
            }
            Ok(())
        }
        EffectExt::LoadWorktrees { session_id } => {
            match client.list_worktrees(&session_id).await {
                Ok(worktrees) => {
                    let _ = tx.send(AppEvent::WorktreesLoaded(worktrees));
                }
                Err(error) => fail(&tx, Text::CtxLoadInfo, error),
            }
            Ok(())
        }
        other => Err(other),
    }
}

/// 读取 `hooks.*` 配置定义并逐项解析生效值（会话作用域优先）。
async fn load_hooks(
    client: &CoreClient,
    session_id: Option<&str>,
) -> Result<Vec<HookEntry>, oc_client::ClientError> {
    let definitions = client.list_config(Some("hooks")).await?;
    let mut entries = Vec::with_capacity(definitions.len());
    for definition in definitions {
        let value = match client.get_config(&definition.config_key, session_id).await {
            Ok(resolved) => value_text(&resolved.value),
            Err(_) => value_text(&definition.default_value),
        };
        entries.push(HookEntry {
            key: definition.config_key,
            value,
            description: definition.description,
        });
    }
    Ok(entries)
}

/// 配置值的可读文本：字符串取原文，其余序列化为紧凑 JSON。
fn value_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// 加载 `/context` 所需数据：会话摘要必选，配置窗口读取失败时降级为 `None`。
async fn load_context(
    client: &CoreClient,
    session_id: &str,
    tx: &mpsc::UnboundedSender<AppEvent>,
) -> Result<(), oc_client::ClientError> {
    let summary = client.session_summary(session_id).await?;
    let configured_window = match client
        .get_config(config_keys::CONTEXT_WINDOW_TOKENS, Some(session_id))
        .await
    {
        Ok(resolved) => resolved.value.as_u64(),
        Err(_) => None,
    };
    let _ = tx.send(AppEvent::ContextLoaded(ContextView {
        summary,
        configured_window,
    }));
    Ok(())
}

/// 把权限解释结果渲染为可读行。
fn explain_lines(tool_name: &str, result: &oc_protocol::PermissionExplainResult) -> Vec<String> {
    let mut lines = vec![
        format!("tool: {tool_name}"),
        format!("action: {}", result.action),
        format!("risk: {:?}", result.risk),
        format!("reason: {}", result.reason),
    ];
    if let Some(rule) = result.matched_rule.as_ref() {
        lines.push(format!("rule: {rule}"));
    }
    lines
}

/// 写入导出文件（自动创建父目录）。
fn write_export(path: &str, content: &str) -> std::io::Result<()> {
    let target = std::path::Path::new(path);
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(target, content)
}
