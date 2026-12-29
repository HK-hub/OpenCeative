//! MCP 会话的资源/提示词目录方法实现。

use std::collections::BTreeMap;

use rmcp::model::{GetPromptRequestParams, ReadResourceRequestParams};
use serde_json::Value;

use crate::harness::execution::CancelToken;
use crate::harness::mcp::{
    McpError, McpPromptDescriptor, McpPromptResult, McpResourceDescriptor, McpResourceReadResult,
    McpResourceTemplateDescriptor,
};

use super::super::catalog_mapping::{
    descriptor_from_prompt, descriptor_from_resource, descriptor_from_resource_template,
    prompt_result, resource_read_result,
};
use super::service::RmcpSession;

/// JSON-RPC `method not found` 错误码。
const RPC_METHOD_NOT_FOUND: i64 = -32_601;

impl RmcpSession {
    pub(super) async fn list_resources_impl(
        &self,
        cancel: &CancelToken,
    ) -> Result<Vec<McpResourceDescriptor>, McpError> {
        if !self.info.capabilities.resources {
            return Ok(Vec::new());
        }
        let guard = self.service.lock().await;
        let service = guard.as_ref().ok_or_else(Self::service_error)?;
        let merged = self
            .await_with_cancel(
                cancel,
                service
                    .peer()
                    .list_all_resources_with_max_pages(self.max_list_pages),
            )
            .await;
        match merged {
            Ok(merged) => Ok(merged
                .items
                .into_iter()
                .map(descriptor_from_resource)
                .collect()),
            Err(McpError::Rpc { code, .. }) if code == RPC_METHOD_NOT_FOUND => Ok(Vec::new()),
            Err(error) => Err(error),
        }
    }

    pub(super) async fn list_resource_templates_impl(
        &self,
        cancel: &CancelToken,
    ) -> Result<Vec<McpResourceTemplateDescriptor>, McpError> {
        if !self.info.capabilities.resources {
            return Ok(Vec::new());
        }
        let guard = self.service.lock().await;
        let service = guard.as_ref().ok_or_else(Self::service_error)?;
        let merged = self
            .await_with_cancel(
                cancel,
                service
                    .peer()
                    .list_all_resource_templates_with_max_pages(self.max_list_pages),
            )
            .await;
        match merged {
            Ok(merged) => Ok(merged
                .items
                .into_iter()
                .map(descriptor_from_resource_template)
                .collect()),
            Err(McpError::Rpc { code, .. }) if code == RPC_METHOD_NOT_FOUND => Ok(Vec::new()),
            Err(error) => Err(error),
        }
    }

    pub(super) async fn read_resource_impl(
        &self,
        uri: String,
        cancel: &CancelToken,
    ) -> Result<McpResourceReadResult, McpError> {
        if !self.info.capabilities.resources {
            return Err(McpError::Unsupported("resources".to_owned()));
        }
        let params = ReadResourceRequestParams::new(uri);
        let guard = self.service.lock().await;
        let service = guard.as_ref().ok_or_else(Self::service_error)?;
        let result = self
            .await_with_cancel(cancel, service.read_resource(params))
            .await?;
        Ok(resource_read_result(result, self.resource_max_bytes))
    }

    pub(super) async fn list_prompts_impl(
        &self,
        cancel: &CancelToken,
    ) -> Result<Vec<McpPromptDescriptor>, McpError> {
        if !self.info.capabilities.prompts {
            return Ok(Vec::new());
        }
        let guard = self.service.lock().await;
        let service = guard.as_ref().ok_or_else(Self::service_error)?;
        let merged = self
            .await_with_cancel(
                cancel,
                service
                    .peer()
                    .list_all_prompts_with_max_pages(self.max_list_pages),
            )
            .await;
        match merged {
            Ok(merged) => Ok(merged
                .items
                .into_iter()
                .map(descriptor_from_prompt)
                .collect()),
            Err(McpError::Rpc { code, .. }) if code == RPC_METHOD_NOT_FOUND => Ok(Vec::new()),
            Err(error) => Err(error),
        }
    }

    pub(super) async fn get_prompt_impl(
        &self,
        name: String,
        arguments: BTreeMap<String, String>,
        cancel: &CancelToken,
    ) -> Result<McpPromptResult, McpError> {
        if !self.info.capabilities.prompts {
            return Err(McpError::Unsupported("prompts".to_owned()));
        }
        let mut params = GetPromptRequestParams::new(name);
        if !arguments.is_empty() {
            let mut map = serde_json::Map::new();
            for (key, value) in arguments {
                map.insert(key, Value::String(value));
            }
            params.arguments = Some(map);
        }
        let guard = self.service.lock().await;
        let service = guard.as_ref().ok_or_else(Self::service_error)?;
        let result = self
            .await_with_cancel(cancel, service.get_prompt(params))
            .await?;
        Ok(prompt_result(result))
    }
}
