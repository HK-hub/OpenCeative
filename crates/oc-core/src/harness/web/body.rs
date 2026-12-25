//! 有界响应体读取与字符截断辅助。

use futures_util::StreamExt;

pub(super) enum BodyReadError {
    TooLarge(usize),
    Transport(String),
}

pub(super) async fn read_bounded_body(
    response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, BodyReadError> {
    if response
        .content_length()
        .is_some_and(|length| length > limit as u64)
    {
        return Err(BodyReadError::TooLarge(limit));
    }
    let mut data = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| BodyReadError::Transport(error.to_string()))?;
        if data.len().saturating_add(chunk.len()) > limit {
            return Err(BodyReadError::TooLarge(limit));
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

pub(super) fn truncate_chars(text: String, limit: usize) -> (String, bool) {
    if text.chars().count() <= limit {
        return (text, false);
    }
    let mut truncated: String = text.chars().take(limit).collect();
    truncated.push_str("\n...[内容已截断]");
    (truncated, true)
}
