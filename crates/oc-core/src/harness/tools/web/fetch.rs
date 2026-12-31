//! `web_fetch` 工具：通过 `WebFetcher` 端口抓取网页并返回模型可读文本。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::harness::web::{WebFetchError, WebFetchRequest, WebFetchResponse, WebFetcher};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{EXTERNAL_WEB_CONTENT_NOTICE, check_cancelled, parse_arguments};

#[derive(Debug, Deserialize)]
struct WebFetchArgs {
    url: String,
}

/// 抓取网页并转换为 Markdown/文本的工具。
pub struct WebFetchTool {
    fetcher: Arc<dyn WebFetcher>,
}

impl WebFetchTool {
    /// 使用注入的网页抓取端口创建工具。
    pub fn new(fetcher: Arc<dyn WebFetcher>) -> Self {
        Self { fetcher }
    }
}

impl Tool for WebFetchTool {
    fn name(&self) -> &str {
        tool_names::WEB_FETCH
    }

    fn description(&self) -> &str {
        "抓取指定 HTTP(S) 网页并返回 Markdown/文本内容；仅允许公网地址，受超时、响应大小与重定向上限约束。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "url": {"type": "string", "minLength": 1, "description": "要抓取的 http/https URL"}
            },
            "required": ["url"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Medium
    }

    fn capabilities(&self) -> ToolCapabilities {
        ToolCapabilities {
            read_only: true,
            mutating: false,
            network: true,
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
            let args: WebFetchArgs = parse_arguments(arguments)?;
            if args.url.trim().is_empty() {
                return Err(ToolError::InvalidArguments("url 不能为空".to_owned()));
            }
            let settings = &context.settings;
            let request = WebFetchRequest {
                url: args.url,
                max_bytes: settings.web_fetch_max_bytes,
                max_chars: settings.web_fetch_max_chars,
                timeout_ms: settings.web_fetch_timeout_ms,
                max_redirects: settings.web_fetch_max_redirects,
                user_agent: settings.web_fetch_user_agent.clone(),
            };
            let response = self
                .fetcher
                .fetch(request, context.cancel.clone())
                .await
                .map_err(map_fetch_error)?;
            Ok(format_fetch_output(&response))
        })
    }
}

fn map_fetch_error(error: WebFetchError) -> ToolError {
    match error {
        WebFetchError::Cancelled => ToolError::Cancelled,
        other => ToolError::Web(other.to_string()),
    }
}

fn format_fetch_output(response: &WebFetchResponse) -> ToolOutput {
    let content_type = response.content_type.as_deref().unwrap_or("unknown");
    let content = format!(
        "{EXTERNAL_WEB_CONTENT_NOTICE}\nURL: {}\nStatus: {}\nContent-Type: {}\nBytes: {}\nTruncated: {}\n\n{}",
        response.final_url,
        response.status,
        content_type,
        response.bytes,
        response.truncated,
        response.body
    );
    ToolOutput {
        content,
        is_error: response.status >= 400,
        attachments: Vec::new(),
    }
}
