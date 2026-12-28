//! `remember` 工具：把跨会话事实写入长期记忆。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::{check_cancelled, parse_arguments};
use crate::harness::memory::{
    MemoryDraft, MemoryKind, MemoryScope, MemorySource, MemoryStore, MemoryTrust,
    MemoryWritePolicy, SecretMemoryPolicy, USER_SCOPE_ID,
};

const DEFAULT_SCOPE: &str = "project";
const DEFAULT_KIND: &str = "fact";
const DEFAULT_IMPORTANCE: u8 = 3;
const REMEMBER_PREFIX: &str = "已写入长期记忆：";
const SCOPE_SESSION_REQUIRES_SESSION: &str = "会话级记忆需要会话上下文";
const WRITE_DISABLED: &str = "记忆写入已被配置关闭（memory.write_enabled=false）";

#[derive(Debug, Clone, Deserialize)]
struct RememberArgs {
    content: String,
    #[serde(default = "default_scope")]
    scope: String,
    #[serde(default = "default_kind")]
    kind: String,
    #[serde(default = "default_importance")]
    importance: u8,
    #[serde(default)]
    pinned: bool,
}

fn default_scope() -> String {
    DEFAULT_SCOPE.to_owned()
}

fn default_kind() -> String {
    DEFAULT_KIND.to_owned()
}

fn default_importance() -> u8 {
    DEFAULT_IMPORTANCE
}

/// 长期记忆写入工具。
pub struct RememberTool {
    store: Arc<dyn MemoryStore>,
}

impl RememberTool {
    /// 使用记忆写入端口创建工具。
    pub fn new(store: Arc<dyn MemoryStore>) -> Self {
        Self { store }
    }
}

impl Tool for RememberTool {
    fn name(&self) -> &str {
        tool_names::REMEMBER
    }

    fn description(&self) -> &str {
        "把值得跨会话保留的事实写入长期记忆；适用于稳定偏好、项目约定与已确认决策。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "content": {"type": "string", "description": "一句话事实，避免包含密钥等敏感信息"},
                "scope": {"type": "string", "enum": ["user", "project", "session"], "default": DEFAULT_SCOPE},
                "kind": {
                    "type": "string",
                    "enum": ["preference", "fact", "decision", "procedure"],
                    "default": DEFAULT_KIND
                },
                "importance": {"type": "integer", "minimum": 1, "maximum": 5, "default": DEFAULT_IMPORTANCE},
                "pinned": {"type": "boolean", "default": false}
            },
            "required": ["content"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            if !context.settings.memory.write_enabled {
                return Ok(ToolOutput::error(WRITE_DISABLED));
            }
            let args: RememberArgs = parse_arguments(arguments)?;
            let scope = MemoryScope::parse(&args.scope).ok_or_else(|| {
                ToolError::InvalidArguments(format!("不支持的记忆作用域：{}", args.scope))
            })?;
            let kind = MemoryKind::parse(&args.kind).ok_or_else(|| {
                ToolError::InvalidArguments(format!("不支持的记忆类型：{}", args.kind))
            })?;
            let scope_id = resolve_scope_id(scope, context)?;
            let policy = SecretMemoryPolicy::new(context.settings.memory.max_content_chars);
            let draft = policy
                .prepare(MemoryDraft {
                    scope,
                    scope_id,
                    kind,
                    content: args.content,
                    importance: args.importance,
                    pinned: args.pinned,
                    source: MemorySource::Tool,
                    trust: MemoryTrust::Verified,
                    session_id: context.session_id.clone(),
                })
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?;
            let entry = self
                .store
                .upsert(draft)
                .await
                .map_err(|error| ToolError::Memory(error.to_string()))?;
            Ok(ToolOutput::success(format!(
                "{REMEMBER_PREFIX}id={}, scope={}, kind={}",
                entry.id,
                entry.scope.as_str(),
                entry.kind.as_str()
            )))
        })
    }
}

fn resolve_scope_id(scope: MemoryScope, context: &ToolContext) -> Result<String, ToolError> {
    match scope {
        MemoryScope::User => Ok(USER_SCOPE_ID.to_owned()),
        MemoryScope::Project => Ok(context.cwd.to_string_lossy().into_owned()),
        MemoryScope::Session => context
            .session_id
            .clone()
            .ok_or_else(|| ToolError::InvalidArguments(SCOPE_SESSION_REQUIRES_SESSION.to_owned())),
    }
}
