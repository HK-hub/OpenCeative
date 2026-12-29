//! `McpClientManager` 端口实现：工具/资源/提示词查询与目录 watch。

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

use serde_json::Value;

use crate::harness::execution::CancelToken;
use crate::harness::mcp::{
    McpError, McpFuture, McpPromptDescriptor, McpPromptResult, McpResourceDescriptor,
    McpResourceReadResult, McpResourceTemplateDescriptor, McpToolCallResult, McpToolDescriptor,
};

use super::super::ports::McpClientManager;
use super::service::DefaultMcpClientManager;
use super::state::cached_list;

impl DefaultMcpClientManager {
    async fn list_resources_impl(
        &self,
        server: &str,
        cancel: CancelToken,
    ) -> Result<Vec<McpResourceDescriptor>, McpError> {
        self.ensure_connected_impl(server).await?;
        let info = self.session(server).await?.info();
        if !info.capabilities.resources {
            return Ok(Vec::new());
        }
        let state = self.state(server)?;
        let fetch_cancel = cancel.clone();
        let fetch_server = server.to_owned();
        cached_list(
            &self.resources,
            &state.resources_generation,
            server,
            move || async move {
                self.with_session_retry(&fetch_server, |session| {
                    let cancel = fetch_cancel.clone();
                    async move { session.list_resources(cancel).await }
                })
                .await
            },
        )
        .await
    }

    async fn list_resource_templates_impl(
        &self,
        server: &str,
        cancel: CancelToken,
    ) -> Result<Vec<McpResourceTemplateDescriptor>, McpError> {
        self.ensure_connected_impl(server).await?;
        let info = self.session(server).await?.info();
        if !info.capabilities.resources {
            return Ok(Vec::new());
        }
        let state = self.state(server)?;
        let fetch_cancel = cancel.clone();
        let fetch_server = server.to_owned();
        cached_list(
            &self.resource_templates,
            &state.resources_generation,
            server,
            move || async move {
                self.with_session_retry(&fetch_server, |session| {
                    let cancel = fetch_cancel.clone();
                    async move { session.list_resource_templates(cancel).await }
                })
                .await
            },
        )
        .await
    }

    async fn list_prompts_impl(
        &self,
        server: &str,
        cancel: CancelToken,
    ) -> Result<Vec<McpPromptDescriptor>, McpError> {
        self.ensure_connected_impl(server).await?;
        let info = self.session(server).await?.info();
        if !info.capabilities.prompts {
            return Ok(Vec::new());
        }
        let state = self.state(server)?;
        let fetch_cancel = cancel.clone();
        let fetch_server = server.to_owned();
        cached_list(
            &self.prompts,
            &state.prompts_generation,
            server,
            move || async move {
                self.with_session_retry(&fetch_server, |session| {
                    let cancel = fetch_cancel.clone();
                    async move { session.list_prompts(cancel).await }
                })
                .await
            },
        )
        .await
    }
}

impl McpClientManager for DefaultMcpClientManager {
    fn ensure_connected(&self, server: &str) -> McpFuture<'_, Result<(), McpError>> {
        let server = server.to_owned();
        Box::pin(async move { self.ensure_connected_impl(&server).await })
    }

    fn list_tools(&self, server: &str) -> McpFuture<'_, Result<Vec<McpToolDescriptor>, McpError>> {
        let server = server.to_owned();
        Box::pin(async move { self.list_tools_impl(&server).await })
    }

    fn call_tool(
        &self,
        server: &str,
        tool_name: &str,
        arguments: Value,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<McpToolCallResult, McpError>> {
        let server = server.to_owned();
        let tool_name = tool_name.to_owned();
        Box::pin(async move {
            let session = self.session(&server).await?;
            let result = session.call_tool(tool_name, arguments, cancel).await;
            if matches!(result, Err(McpError::Transport(_))) {
                // 非幂等工具调用失败后不做自动重试，仅清理会话，下一次调用重新建立。
                self.drop_session(&server).await;
            }
            result
        })
    }

    fn refresh_tools(
        &self,
        server: &str,
    ) -> McpFuture<'_, Result<Vec<McpToolDescriptor>, McpError>> {
        let server = server.to_owned();
        Box::pin(async move { self.refresh_tools_impl(&server).await })
    }

    fn server_names(&self) -> Vec<String> {
        self.servers.keys().cloned().collect()
    }

    fn list_resources(
        &self,
        server: &str,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<Vec<McpResourceDescriptor>, McpError>> {
        let server = server.to_owned();
        Box::pin(async move { self.list_resources_impl(&server, cancel).await })
    }

    fn list_resource_templates(
        &self,
        server: &str,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<Vec<McpResourceTemplateDescriptor>, McpError>> {
        let server = server.to_owned();
        Box::pin(async move { self.list_resource_templates_impl(&server, cancel).await })
    }

    fn read_resource(
        &self,
        server: &str,
        uri: String,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<McpResourceReadResult, McpError>> {
        let server = server.to_owned();
        Box::pin(async move {
            self.ensure_connected_impl(&server).await?;
            let info = self.session(&server).await?.info();
            if !info.capabilities.resources {
                return Err(McpError::Unsupported("resources".to_owned()));
            }
            let fetch_cancel = cancel.clone();
            self.with_session_retry(&server, |session| {
                let cancel = fetch_cancel.clone();
                let uri = uri.clone();
                async move { session.read_resource(uri, cancel).await }
            })
            .await
        })
    }

    fn list_prompts(
        &self,
        server: &str,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<Vec<McpPromptDescriptor>, McpError>> {
        let server = server.to_owned();
        Box::pin(async move { self.list_prompts_impl(&server, cancel).await })
    }

    fn get_prompt(
        &self,
        server: &str,
        name: String,
        arguments: BTreeMap<String, String>,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<McpPromptResult, McpError>> {
        let server = server.to_owned();
        Box::pin(async move {
            self.ensure_connected_impl(&server).await?;
            let info = self.session(&server).await?.info();
            if !info.capabilities.prompts {
                return Err(McpError::Unsupported("prompts".to_owned()));
            }
            let fetch_cancel = cancel.clone();
            self.with_session_retry(&server, |session| {
                let cancel = fetch_cancel.clone();
                let name = name.clone();
                let arguments = arguments.clone();
                async move { session.get_prompt(name, arguments, cancel).await }
            })
            .await
        })
    }

    fn tool_list_revision(&self, server: &str) -> u64 {
        self.states
            .get(server)
            .map(|state| state.tool_revision.load(Ordering::Acquire))
            .unwrap_or(0)
    }

    fn catalog_change_revision(&self) -> u64 {
        self.watch.current()
    }

    fn wait_catalog_change(&self, since: u64) -> McpFuture<'_, Result<u64, McpError>> {
        Box::pin(async move { self.wait_change_impl(since).await })
    }
}
