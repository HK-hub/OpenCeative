//! `subagent` 工具：委派独立上下文的子代理（同步等待或后台运行）并返回结果/会话标识。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::contract::{Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::support::{check_cancelled, parse_arguments};
use crate::harness::subagent::{
    DEFAULT_SUBAGENT_TYPE, SubagentError, SubagentIsolation, SubagentLaunch, SubagentManager,
    SubagentOutcome, SubagentProfileInfo, SubagentRequest, SubagentSnapshot, SubagentWorktree,
};

mod kill;
mod list;
mod resume;
mod wait;

pub use kill::SubagentKillTool;
pub use list::SubagentListTool;
pub use resume::SubagentResumeTool;
pub use wait::SubagentWaitTool;

pub(super) const NO_SESSION: &str = "子代理工具需要会话上下文";
const COMPLETED_PREFIX: &str = "子代理已完成：";
const BACKGROUND_PREFIX: &str = "子代理已在后台启动：";
const BACKGROUND_GUIDE: &str = "。完成后会自动通知父会话，不要忙等轮询；可用 subagent_wait 等待结果、subagent_list 查询状态、subagent_kill 终止。";

#[derive(Debug, Clone, Deserialize)]
struct SubagentArgs {
    description: String,
    prompt: String,
    #[serde(default)]
    subagent_type: Option<String>,
    #[serde(default)]
    run_in_background: bool,
    #[serde(default)]
    fork_context: bool,
    #[serde(default)]
    isolation: Option<String>,
    #[serde(default)]
    model: Option<String>,
}

/// 子代理委派工具。
pub struct SubagentTool {
    manager: Arc<dyn SubagentManager>,
    description: String,
    schema: Value,
}

impl SubagentTool {
    /// 依据当前注册的子代理类型构建工具描述与参数 schema。
    pub fn new(manager: Arc<dyn SubagentManager>) -> Self {
        let profiles = manager.profiles();
        let names: Vec<String> = profiles
            .iter()
            .map(|profile| profile.name.clone())
            .collect();
        let description = build_description(&profiles);
        let schema = build_schema(names);
        Self {
            manager,
            description,
            schema,
        }
    }
}

fn build_description(profiles: &[SubagentProfileInfo]) -> String {
    let mut type_lines = String::new();
    for profile in profiles {
        type_lines.push_str(&format!("\n- `{}`：{}", profile.name, profile.description));
    }
    format!(
        "委派一个独立上下文的子代理执行任务。子代理看不到父对话历史，prompt 必须自包含；子代理只返回最终结论，不返回中间工具调用细节。可用类型：{type_lines}\n默认同步等待并返回最终结论；设置 run_in_background=true 立即返回 session_id，完成后 harness 会把结果注入父会话（父会话空闲时自动开启新 turn），不要忙等轮询。后台子代理可用 subagent_list 查询、subagent_wait 等待、subagent_kill 终止。多个子代理会并行修改同一 Git 仓库时设置 isolation=\"worktree\"，让子代理在独立临时 worktree 中执行：无改动自动清理，有改动保留并在结果中返回路径与分支。仅在任务独立、可分解或需跨多文件检索时使用；一两次工具调用能完成的小事不要委派。"
    )
}

fn build_schema(names: Vec<String>) -> Value {
    json!({
        "type": "object",
        "properties": {
            "description": {
                "type": "string",
                "minLength": 1,
                "maxLength": crate::harness::subagent::MAX_SUBAGENT_DESCRIPTION_CHARS,
                "description": "任务的简短标签（3-5 个词），用于展示"
            },
            "prompt": {
                "type": "string",
                "minLength": 1,
                "description": "交给子代理的完整、自包含任务说明；子代理看不到父对话上下文"
            },
            "subagent_type": {
                "type": "string",
                "enum": names,
                "description": "子代理类型；省略时使用 general-purpose"
            },
            "run_in_background": {
                "type": "boolean",
                "description": "true 立即返回 session_id 并在后台运行，完成后自动通知父会话；默认 false 同步等待最终结论"
            },
            "fork_context": {
                "type": "boolean",
                "description": "true 时复制父会话已有消息到子会话作为上下文；默认 false（自包含 prompt）"
            },
            "isolation": {
                "type": "string",
                "enum": ["none", "worktree"],
                "description": "可选隔离模式；worktree 为子代理创建临时 Git worktree（<repo_root>/.opencreative/worktrees/subagent-<id>），文件修改不污染主工作区；无改动自动清理，有改动保留并返回 worktree 路径/分支；默认 none"
            },
            "model": {
                "type": "string",
                "maxLength": crate::harness::subagent::MAX_SUBAGENT_MODEL_CHARS,
                "description": "可选模型覆盖；省略时使用子代理类型配置的模型，两者都未配置时继承父会话当前模型。显式指定模型失败时不会自动切换其他模型，错误会返回父代理决定"
            }
        },
        "required": ["description", "prompt"],
        "additionalProperties": false
    })
}

impl Tool for SubagentTool {
    fn name(&self) -> &str {
        tool_names::SUBAGENT
    }

    fn description(&self) -> &str {
        &self.description
    }

    fn parameters_schema(&self) -> Value {
        self.schema.clone()
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Medium
    }

    fn capabilities(&self) -> ToolCapabilities {
        ToolCapabilities {
            read_only: false,
            mutating: true,
            network: false,
            process: false,
        }
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let parent_session_id = require_session(context)?;
            let args: SubagentArgs = parse_arguments(arguments)?;
            let isolation = parse_isolation(args.isolation.as_deref())?;
            let request = SubagentRequest {
                parent_session_id,
                description: args.description,
                prompt: args.prompt,
                subagent_type: args
                    .subagent_type
                    .unwrap_or_else(|| DEFAULT_SUBAGENT_TYPE.to_owned()),
                run_in_background: args.run_in_background,
                fork_context: args.fork_context,
                isolation,
                model: args.model,
                parent_policy: context.current_model_policy.clone(),
            };
            let launch = self
                .manager
                .spawn(request, context.cancel.clone())
                .await
                .map_err(map_subagent_error)?;
            Ok(match launch {
                SubagentLaunch::Completed(outcome) => {
                    ToolOutput::success(format_completed(&outcome))
                }
                SubagentLaunch::Started(snapshot) => ToolOutput::success(format_started(&snapshot)),
            })
        })
    }
}

fn parse_isolation(raw: Option<&str>) -> Result<SubagentIsolation, ToolError> {
    match raw {
        None => Ok(SubagentIsolation::None),
        Some(value) => SubagentIsolation::parse(value).ok_or_else(|| {
            ToolError::InvalidArguments(format!("isolation 仅支持 none 或 worktree，收到：{value}"))
        }),
    }
}

pub(super) fn format_completed(outcome: &SubagentOutcome) -> String {
    format!(
        "{COMPLETED_PREFIX}session_id={} type={} model_calls={}\n{}{}",
        outcome.session_id,
        outcome.subagent_type,
        outcome.model_calls,
        outcome.final_response,
        worktree_line(outcome.worktree.as_ref())
    )
}

pub(super) fn format_started(snapshot: &SubagentSnapshot) -> String {
    format!(
        "{BACKGROUND_PREFIX}session_id={} type={} description={}{BACKGROUND_GUIDE}{}",
        snapshot.session_id,
        snapshot.subagent_type,
        snapshot.description,
        worktree_line(snapshot.worktree.as_ref())
    )
}

fn worktree_line(worktree: Option<&SubagentWorktree>) -> String {
    let Some(worktree) = worktree else {
        return String::new();
    };
    if worktree.retained {
        format!(
            "\n隔离 worktree：name={} branch={} path={} 已保留（未提交文件 {}，领先提交 {}）",
            worktree.name,
            worktree.branch,
            worktree.path,
            worktree.dirty_files,
            worktree.dirty_commits
        )
    } else {
        format!(
            "\n隔离 worktree：name={} branch={} 无改动已自动清理",
            worktree.name, worktree.branch
        )
    }
}

pub(super) fn require_session(context: &ToolContext) -> Result<String, ToolError> {
    context
        .session_id
        .clone()
        .ok_or_else(|| ToolError::InvalidArguments(NO_SESSION.to_owned()))
}

pub(super) fn map_subagent_error(error: SubagentError) -> ToolError {
    match error {
        SubagentError::InvalidRequest(_) | SubagentError::UnknownProfile(_) => {
            ToolError::InvalidArguments(error.to_string())
        }
        SubagentError::Cancelled { .. } => ToolError::Cancelled,
        other => ToolError::Subagent(other.to_string()),
    }
}

/// 等待父 turn 取消信号；通道发送端被释放时视为永不取消（测试夹具常见）。
pub(super) async fn wait_for_cancel(cancel: &mut tokio::sync::watch::Receiver<bool>) {
    loop {
        if *cancel.borrow() {
            return;
        }
        match cancel.changed().await {
            Ok(()) => {}
            Err(_) => std::future::pending::<()>().await,
        }
    }
}
