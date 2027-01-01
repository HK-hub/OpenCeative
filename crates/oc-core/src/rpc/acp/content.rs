//! ACP 内容块到 Core 提示词与附件的转换。

use oc_protocol::{MessageAttachment, MessageAttachmentKind};

use super::AcpError;

/// 将 ACP 提示词内容块转换为文本与多模态附件。
///
/// 文本、资源链接与内嵌文本资源拼接为提示词正文；图片与二进制资源转为
/// `MessageAttachment`；audio 暂不支持并返回可读错误。
pub(super) fn convert_prompt(
    blocks: Vec<agent_client_protocol::schema::v1::ContentBlock>,
) -> Result<(String, Vec<MessageAttachment>), AcpError> {
    use agent_client_protocol::schema::v1 as acp;

    let mut texts = Vec::new();
    let mut attachments = Vec::new();
    for block in blocks {
        match block {
            acp::ContentBlock::Text(text) => texts.push(text.text),
            acp::ContentBlock::Image(image) => attachments.push(MessageAttachment {
                kind: MessageAttachmentKind::Image,
                name: image.uri.clone(),
                mime_type: image.mime_type,
                data_base64: Some(image.data),
                url: None,
            }),
            acp::ContentBlock::Audio(_) => {
                return Err(AcpError::InvalidRequest(
                    "ACP 适配器暂不支持 audio 内容块".to_owned(),
                ));
            }
            acp::ContentBlock::ResourceLink(link) => {
                texts.push(format!("[资源] {}：{}", link.name, link.uri));
            }
            acp::ContentBlock::Resource(resource) => match resource.resource {
                acp::EmbeddedResourceResource::TextResourceContents(text) => texts.push(text.text),
                acp::EmbeddedResourceResource::BlobResourceContents(blob) => {
                    attachments.push(MessageAttachment {
                        kind: MessageAttachmentKind::File,
                        name: Some(blob.uri.clone()),
                        mime_type: blob
                            .mime_type
                            .unwrap_or_else(|| "application/octet-stream".to_owned()),
                        data_base64: Some(blob.blob),
                        url: None,
                    });
                }
                _ => {
                    return Err(AcpError::InvalidRequest(
                        "ACP 适配器收到未知内嵌资源类型".to_owned(),
                    ));
                }
            },
            _ => {
                return Err(AcpError::InvalidRequest(
                    "ACP 适配器收到未知内容块类型".to_owned(),
                ));
            }
        }
    }
    Ok((texts.join("\n\n"), attachments))
}
