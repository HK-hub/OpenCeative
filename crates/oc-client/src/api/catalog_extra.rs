//! 目录与治理类只读/管理 RPC：提示词模板、记忆、技能加载、事件触发、
//! MCP elicitation 与权限解释。

use oc_protocol::{
    EventTriggerDeleteParams, EventTriggerDeleteResult, EventTriggerDto, EventTriggerListParams,
    EventTriggerListResult, McpElicitationActionDto, McpElicitationDto, McpElicitationListResult,
    McpElicitationRespondParams, McpElicitationRespondResult, MemoryDeleteParams,
    MemoryDeleteResult, MemoryEntryDto, MemoryListParams, MemoryListResult,
    PermissionExplainParams, PermissionExplainResult, PromptListResult, PromptPreviewParams,
    PromptPreviewResult, PromptTemplateDescriptor, SkillLoadParams, SkillLoadResult, methods,
};
use serde_json::Value;

use crate::client::CoreClient;
use crate::error::ClientError;

impl CoreClient {
    /// 列出内置系统提示词模板。
    pub async fn list_prompts(&self) -> Result<Vec<PromptTemplateDescriptor>, ClientError> {
        let result: PromptListResult = self.call(methods::PROMPT_LIST, &()).await?;
        Ok(result.templates)
    }

    /// 预览指定模板的完整系统提示词装配结果。
    pub async fn preview_prompt(
        &self,
        params: PromptPreviewParams,
    ) -> Result<PromptPreviewResult, ClientError> {
        self.call(methods::PROMPT_PREVIEW, &params).await
    }

    /// 列出长期记忆条目（全部过滤条件可选）。
    pub async fn list_memories(
        &self,
        params: MemoryListParams,
    ) -> Result<Vec<MemoryEntryDto>, ClientError> {
        let result: MemoryListResult = self.call(methods::MEMORY_LIST, &params).await?;
        Ok(result.entries)
    }

    /// 删除一条长期记忆。
    pub async fn delete_memory(&self, id: &str) -> Result<MemoryDeleteResult, ClientError> {
        self.call(
            methods::MEMORY_DELETE,
            &MemoryDeleteParams { id: id.to_owned() },
        )
        .await
    }

    /// 按需加载技能正文与资源清单。
    pub async fn load_skill(
        &self,
        project_id: &str,
        name: &str,
    ) -> Result<SkillLoadResult, ClientError> {
        self.call(
            methods::SKILL_LOAD,
            &SkillLoadParams {
                project_id: project_id.to_owned(),
                name: name.to_owned(),
            },
        )
        .await
    }

    /// 列出会话事件触发规则。
    pub async fn list_event_triggers(
        &self,
        session_id: &str,
    ) -> Result<Vec<EventTriggerDto>, ClientError> {
        let result: EventTriggerListResult = self
            .call(
                methods::EVENT_TRIGGER_LIST,
                &EventTriggerListParams {
                    session_id: session_id.to_owned(),
                },
            )
            .await?;
        Ok(result.triggers)
    }

    /// 删除一条事件触发规则。
    pub async fn delete_event_trigger(
        &self,
        session_id: &str,
        trigger_id: &str,
    ) -> Result<EventTriggerDeleteResult, ClientError> {
        self.call(
            methods::EVENT_TRIGGER_DELETE,
            &EventTriggerDeleteParams {
                session_id: session_id.to_owned(),
                trigger_id: trigger_id.to_owned(),
            },
        )
        .await
    }

    /// 列出挂起中的 MCP elicitation 请求。
    pub async fn list_mcp_elicitations(&self) -> Result<Vec<McpElicitationDto>, ClientError> {
        let result: McpElicitationListResult =
            self.call(methods::MCP_ELICITATION_LIST, &()).await?;
        Ok(result.pending)
    }

    /// 响应一条 MCP elicitation 请求。
    pub async fn respond_mcp_elicitation(
        &self,
        id: &str,
        action: McpElicitationActionDto,
        content: Option<Value>,
    ) -> Result<McpElicitationRespondResult, ClientError> {
        self.call(
            methods::MCP_ELICITATION_RESPOND,
            &McpElicitationRespondParams {
                id: id.to_owned(),
                action,
                content,
            },
        )
        .await
    }

    /// 解释某工具调用在当前会话作用域下的权限处置与命中规则。
    pub async fn explain_permission(
        &self,
        session_id: &str,
        tool_name: &str,
        arguments: Value,
    ) -> Result<PermissionExplainResult, ClientError> {
        self.call(
            methods::PERMISSION_EXPLAIN,
            &PermissionExplainParams {
                session_id: session_id.to_owned(),
                tool_name: tool_name.to_owned(),
                arguments,
            },
        )
        .await
    }
}
