//! `web_search` 工具：通过 `WebSearchBackend` 端口执行搜索并格式化引用结果。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::harness::settings::{HarnessSettings, MAX_WEB_SEARCH_RESULTS};
use crate::harness::web::{
    WebSearchAutoRequest, WebSearchBackend, WebSearchError, WebSearchProviderId, WebSearchRequest,
    WebSearchResponse, WebSearchSelection, WebSearchTarget,
};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{EXTERNAL_WEB_CONTENT_NOTICE, check_cancelled, parse_arguments};

#[derive(Debug, Deserialize)]
struct WebSearchArgs {
    query: String,
    #[serde(default)]
    max_results: Option<usize>,
}

/// 执行 Web 搜索并返回标题、URL 与摘要的工具。
pub struct WebSearchTool {
    backend: Arc<dyn WebSearchBackend>,
}

impl WebSearchTool {
    /// 使用注入的搜索后端创建工具。
    pub fn new(backend: Arc<dyn WebSearchBackend>) -> Self {
        Self { backend }
    }
}

impl Tool for WebSearchTool {
    fn name(&self) -> &str {
        tool_names::WEB_SEARCH
    }

    fn description(&self) -> &str {
        "搜索公开网页并返回标题、URL 与摘要；结果来自外部服务，需自行核实并引用来源。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": {"type": "string", "minLength": 1, "description": "搜索查询"},
                "max_results": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": MAX_WEB_SEARCH_RESULTS,
                    "description": "可选返回结果数上限"
                }
            },
            "required": ["query"],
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
            let args: WebSearchArgs = parse_arguments(arguments)?;
            if args.query.trim().is_empty() {
                return Err(ToolError::InvalidArguments("query 不能为空".to_owned()));
            }
            let settings = &context.settings;
            let search = &settings.web_search;
            let max_results = args.max_results.unwrap_or(search.max_results);
            if max_results == 0 || max_results > MAX_WEB_SEARCH_RESULTS {
                return Err(ToolError::InvalidArguments(format!(
                    "max_results 必须在 1..={MAX_WEB_SEARCH_RESULTS} 范围内"
                )));
            }
            let request = build_search_request(settings, args.query, max_results);
            let response = self
                .backend
                .search(request, context.cancel.clone())
                .await
                .map_err(map_search_error)?;
            Ok(format_search_output(&response))
        })
    }
}

fn build_search_request(
    settings: &HarnessSettings,
    query: String,
    max_results: usize,
) -> WebSearchRequest {
    let search = &settings.web_search;
    let (provider, endpoint, credential_ref, auto) = match search.provider {
        WebSearchSelection::Provider(id) => {
            let target = search.settings_for(id);
            (
                id.as_str().to_owned(),
                target.base_url.clone(),
                target.credential_ref.clone(),
                None,
            )
        }
        WebSearchSelection::Auto => {
            let targets = search
                .auto
                .order
                .iter()
                .map(|id| {
                    let target = search.settings_for(*id);
                    WebSearchTarget {
                        provider: id.as_str().to_owned(),
                        endpoint: target.base_url.clone(),
                        credential_ref: target.credential_ref.clone(),
                    }
                })
                .collect();
            (
                "auto".to_owned(),
                String::new(),
                None,
                Some(WebSearchAutoRequest {
                    strategy: search.auto.strategy,
                    targets,
                    cooldown_ms: search.auto.cooldown_ms,
                    max_retries: search.auto.max_retries,
                }),
            )
        }
    };
    WebSearchRequest {
        provider,
        query,
        max_results,
        endpoint,
        credential_ref,
        timeout_ms: search.timeout_ms,
        user_agent: settings.web_fetch_user_agent.clone(),
        auto,
    }
}

fn map_search_error(error: WebSearchError) -> ToolError {
    match error {
        WebSearchError::Cancelled => ToolError::Cancelled,
        other => ToolError::Web(other.to_string()),
    }
}

fn format_search_output(response: &WebSearchResponse) -> ToolOutput {
    let provider_name = WebSearchProviderId::parse(&response.provider)
        .map(WebSearchProviderId::display_name)
        .unwrap_or(response.provider.as_str());
    let mut content = format!(
        "{EXTERNAL_WEB_CONTENT_NOTICE}\nProvider: {}\nQuery: {}\n",
        provider_name, response.query
    );
    if response.results.is_empty() {
        content.push_str("未找到搜索结果。");
    } else {
        content.push_str(&format!("Results ({}):\n", response.results.len()));
        for (index, result) in response.results.iter().enumerate() {
            content.push_str(&format!(
                "{}. {}\n   URL: {}\n   {}\n",
                index + 1,
                result.title,
                result.url,
                result.description
            ));
        }
    }
    if response.truncated {
        content.push_str("\n[结果已按 max_results 截断]");
    }
    ToolOutput {
        content,
        is_error: false,
        attachments: Vec::new(),
    }
}
