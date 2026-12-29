//! rmcp 配置、连接信息、错误与工具结果的映射逻辑。

use std::borrow::Cow;

use rmcp::model::{
    CallToolResult, ClientCapabilities, ClientConfig, ElicitationCapability,
    FormElicitationCapability, Implementation, ProtocolVersion, SamplingCapability,
    TASKS_EXTENSION_ID, Tool as RmcpTool,
};
use rmcp::service::{
    ClientInitializeError, ClientLifecycleMode, RoleClient, RunningService, ServiceError,
};
use serde_json::Value;

use crate::harness::mcp::{McpError, McpHandshakeMode};

use super::types::{
    McpConnectionInfo, McpProtocolEra, McpSessionOptions, McpToolCallResult, McpToolDescriptor,
};

pub(super) fn build_client_config(options: &McpSessionOptions) -> ClientConfig {
    let protocol_version = match options.handshake {
        McpHandshakeMode::Legacy => ProtocolVersion::LATEST_WITH_INITIALIZE,
        McpHandshakeMode::Auto | McpHandshakeMode::Modern => ProtocolVersion::V_2026_07_28,
    };
    let mut capabilities = ClientCapabilities::default();
    if options.client_capabilities.sampling {
        capabilities.sampling = Some(SamplingCapability::default());
    }
    if options.client_capabilities.elicitation {
        capabilities.elicitation =
            Some(ElicitationCapability::new().with_form(FormElicitationCapability::new()));
    }
    if options.client_capabilities.tasks {
        capabilities.extensions = Some(std::collections::BTreeMap::from([(
            TASKS_EXTENSION_ID.to_owned(),
            serde_json::Map::new(),
        )]));
    }
    ClientConfig::new(
        capabilities,
        Implementation::new(options.client_name.clone(), options.client_version.clone()),
    )
    .with_protocol_version(protocol_version)
}

pub(super) fn lifecycle_mode(mode: McpHandshakeMode) -> ClientLifecycleMode {
    match mode {
        McpHandshakeMode::Legacy => ClientLifecycleMode::Initialize,
        McpHandshakeMode::Modern => ClientLifecycleMode::Discover {
            preferred_versions: vec![ProtocolVersion::V_2026_07_28],
        },
        McpHandshakeMode::Auto => ClientLifecycleMode::Auto {
            preferred_versions: vec![ProtocolVersion::V_2026_07_28],
            legacy_version: Some(ProtocolVersion::LATEST_WITH_INITIALIZE),
        },
    }
}

pub(super) fn connection_info_from_service(
    service: &RunningService<RoleClient, impl rmcp::handler::client::ClientHandler>,
    mode: McpHandshakeMode,
) -> McpConnectionInfo {
    let peer_info = service.peer_info();
    let protocol_version = peer_info
        .as_ref()
        .map(|info| info.protocol_version.clone())
        .unwrap_or_else(|| match mode {
            McpHandshakeMode::Legacy => ProtocolVersion::LATEST_WITH_INITIALIZE,
            McpHandshakeMode::Auto | McpHandshakeMode::Modern => ProtocolVersion::V_2026_07_28,
        });
    let era = if protocol_version.has_initialize() {
        McpProtocolEra::Legacy
    } else {
        McpProtocolEra::Stateless2026
    };
    let server_capabilities = peer_info
        .as_ref()
        .and_then(|info| serde_json::to_value(&info.capabilities).ok())
        .unwrap_or(Value::Null);
    let capabilities = crate::harness::mcp::McpServerCapabilities::from_value(&server_capabilities);
    let server_info = peer_info
        .as_ref()
        .and_then(|info| serde_json::to_value(&info.server_info).ok())
        .unwrap_or(Value::Null);
    let instructions = peer_info
        .as_ref()
        .and_then(|info| info.instructions.clone());
    McpConnectionInfo {
        era,
        protocol_version: protocol_version.as_str().to_owned(),
        server_capabilities,
        capabilities,
        server_info,
        instructions,
    }
}

pub(super) fn descriptor_from_rmcp(tool: RmcpTool) -> Result<McpToolDescriptor, McpError> {
    let name = tool.name.trim().to_owned();
    if name.is_empty() {
        return Err(McpError::Protocol(
            "MCP tools/list 返回了空名称工具".to_owned(),
        ));
    }
    let description = tool.description.map(Cow::into_owned).unwrap_or_default();
    let input_schema = Value::Object((*tool.input_schema).clone());
    Ok(McpToolDescriptor {
        name,
        description,
        input_schema,
    })
}

pub(super) fn parse_call_result(result: CallToolResult) -> Result<McpToolCallResult, McpError> {
    let raw = serde_json::to_value(&result)
        .map_err(|error| McpError::Protocol(format!("序列化 MCP 工具结果失败：{error}")))?;
    let is_error = result.is_error.unwrap_or(false);
    let mut text_parts = Vec::new();
    if let Some(blocks) = raw.get("content").and_then(Value::as_array) {
        for block in blocks {
            match block.get("type").and_then(Value::as_str) {
                Some("text") => {
                    if let Some(text) = block.get("text").and_then(Value::as_str) {
                        text_parts.push(text.to_owned());
                    }
                }
                Some(other) => text_parts.push(format!("[{other} 内容]")),
                None => {}
            }
        }
    }
    let content = if text_parts.is_empty() {
        raw.get("structuredContent")
            .filter(|value| !value.is_null())
            .map(|value| serde_json::to_string_pretty(value).unwrap_or_default())
            .unwrap_or_else(|| raw.to_string())
    } else {
        text_parts.join("\n")
    };
    Ok(McpToolCallResult {
        content,
        is_error,
        raw,
    })
}

pub(super) fn map_initialize_error(error: ClientInitializeError) -> McpError {
    match error {
        ClientInitializeError::JsonRpcError(data) => McpError::from_rpc(
            i64::from(data.code.0),
            data.message.to_string(),
            data.data.as_ref(),
        ),
        ClientInitializeError::NoCompatibleProtocolVersion {
            server_supported, ..
        } => McpError::UnsupportedProtocolVersion {
            supported: server_supported
                .iter()
                .map(|version| version.as_str().to_owned())
                .collect(),
        },
        ClientInitializeError::Cancelled => McpError::Cancelled,
        ClientInitializeError::ConnectionClosed(message) => McpError::Transport(message),
        ClientInitializeError::TransportError { error, context } => {
            McpError::Transport(format!("{context}: {error}"))
        }
        ClientInitializeError::LegacyFallbackFailed { discover, fallback } => {
            map_legacy_fallback_error(*discover, *fallback)
        }
        other => McpError::Protocol(other.to_string()),
    }
}

fn map_legacy_fallback_error(
    discover: ClientInitializeError,
    fallback: ClientInitializeError,
) -> McpError {
    let mapped = map_initialize_error(fallback);
    if matches!(
        mapped,
        McpError::Auth(_)
            | McpError::HttpStatus { .. }
            | McpError::UnsupportedProtocolVersion { .. }
            | McpError::HeaderMismatch(_)
            | McpError::MissingClientCapability(_)
    ) {
        return mapped;
    }
    let mapped_discover = map_initialize_error(discover);
    match mapped_discover {
        McpError::Auth(_) | McpError::HttpStatus { .. } => mapped_discover,
        _ => mapped,
    }
}

pub(super) fn map_service_error(error: ServiceError) -> McpError {
    match error {
        ServiceError::McpError(data) => McpError::from_rpc(
            i64::from(data.code.0),
            data.message.to_string(),
            data.data.as_ref(),
        ),
        ServiceError::Cancelled { .. } => McpError::Cancelled,
        ServiceError::Timeout { timeout } => {
            McpError::Timeout(u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX))
        }
        ServiceError::TransportClosed => McpError::Transport("MCP 连接已关闭".to_owned()),
        ServiceError::TransportSend(error) => McpError::Transport(error.to_string()),
        ServiceError::ResponseTooLarge { max_line_length } => {
            McpError::Protocol(format!("MCP 响应超过 {max_line_length} 字节上限"))
        }
        other => McpError::Protocol(other.to_string()),
    }
}
