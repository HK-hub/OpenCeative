//! MCP 资源与提示词结果到本项目 DTO 的映射。

use rmcp::model::{
    ContentBlock, GetPromptResult, Prompt as RmcpPrompt, ReadResourceResult,
    Resource as RmcpResource, ResourceContents, ResourceTemplate, Role,
};

use crate::harness::mcp::{
    McpPromptArgument, McpPromptDescriptor, McpPromptMessage, McpPromptResult, McpResourceContent,
    McpResourceDescriptor, McpResourceReadResult, McpResourceTemplateDescriptor,
};

pub(super) fn descriptor_from_resource(resource: RmcpResource) -> McpResourceDescriptor {
    McpResourceDescriptor {
        uri: resource.uri,
        name: resource.name,
        title: resource.title,
        description: resource.description,
        mime_type: resource.mime_type,
        size: resource.size,
    }
}

pub(super) fn descriptor_from_resource_template(
    template: ResourceTemplate,
) -> McpResourceTemplateDescriptor {
    McpResourceTemplateDescriptor {
        uri_template: template.uri_template,
        name: template.name,
        title: template.title,
        description: template.description,
        mime_type: template.mime_type,
    }
}

pub(super) fn resource_read_result(
    result: ReadResourceResult,
    max_bytes: usize,
) -> McpResourceReadResult {
    let contents = result
        .contents
        .into_iter()
        .map(|content| match content {
            ResourceContents::TextResourceContents {
                uri,
                mime_type,
                text,
                ..
            } => {
                let original_bytes = text.len();
                let (text, truncated) = truncate_text(text, max_bytes);
                McpResourceContent::Text {
                    uri,
                    mime_type,
                    text,
                    truncated,
                    original_bytes,
                }
            }
            ResourceContents::BlobResourceContents {
                uri,
                mime_type,
                blob,
                ..
            } => McpResourceContent::Blob {
                uri,
                mime_type,
                size_bytes: decoded_base64_len(&blob),
            },
            _ => McpResourceContent::Blob {
                uri: String::new(),
                mime_type: None,
                size_bytes: 0,
            },
        })
        .collect();
    McpResourceReadResult { contents }
}

pub(super) fn descriptor_from_prompt(prompt: RmcpPrompt) -> McpPromptDescriptor {
    let arguments = prompt
        .arguments
        .unwrap_or_default()
        .into_iter()
        .map(|argument| McpPromptArgument {
            name: argument.name,
            description: argument.description,
            required: argument.required.unwrap_or(false),
        })
        .collect();
    McpPromptDescriptor {
        name: prompt.name,
        title: prompt.title,
        description: prompt.description,
        arguments,
    }
}

pub(super) fn prompt_result(result: GetPromptResult) -> McpPromptResult {
    let messages = result
        .messages
        .into_iter()
        .map(|message| McpPromptMessage {
            role: role_name(&message.role),
            content: content_block_text(&message.content),
        })
        .collect();
    McpPromptResult {
        description: result.description,
        messages,
    }
}

fn role_name(role: &Role) -> String {
    match role {
        Role::User => "user".to_owned(),
        Role::Assistant => "assistant".to_owned(),
    }
}

fn content_block_text(block: &ContentBlock) -> String {
    match block {
        ContentBlock::Text(text) => text.text.clone(),
        ContentBlock::Image(image) => format!(
            "[image: {}, base64 {} 字节]",
            image.mime_type,
            image.data.len()
        ),
        ContentBlock::Audio(audio) => format!(
            "[audio: {}, base64 {} 字节]",
            audio.mime_type,
            audio.data.len()
        ),
        ContentBlock::ResourceLink(resource) => {
            format!("[resource_link: {} ({})]", resource.uri, resource.name)
        }
        ContentBlock::Resource(embedded) => match &embedded.resource {
            ResourceContents::TextResourceContents {
                uri,
                mime_type,
                text,
                ..
            } => format!(
                "[embedded resource: {uri}{}]\n{text}",
                mime_suffix(mime_type.as_deref())
            ),
            ResourceContents::BlobResourceContents {
                uri,
                mime_type,
                blob,
                ..
            } => format!(
                "[embedded binary resource: {uri}{}, base64 {} 字节]",
                mime_suffix(mime_type.as_deref()),
                blob.len()
            ),
            _ => "[embedded resource]".to_owned(),
        },
        _ => "[unsupported content block]".to_owned(),
    }
}

fn mime_suffix(mime_type: Option<&str>) -> String {
    mime_type
        .map(|mime| format!(", mime={mime}"))
        .unwrap_or_default()
}

/// 在 UTF-8 字符边界内截断到 `max_bytes`。
pub(crate) fn truncate_text(text: String, max_bytes: usize) -> (String, bool) {
    if text.len() <= max_bytes {
        return (text, false);
    }
    let mut end = 0;
    for (index, character) in text.char_indices() {
        let next = index + character.len_utf8();
        if next > max_bytes {
            break;
        }
        end = next;
    }
    (text[..end].to_owned(), true)
}

/// 估算 base64 字符串解码后的字节数（不实际解码）。
fn decoded_base64_len(encoded: &str) -> usize {
    let trimmed = encoded.trim_end_matches('=');
    trimmed.len() * 3 / 4
}
