//! OpenAI Responses SSE 事件流解析。

mod decode;
mod parser;

pub(crate) use parser::ResponsesParser;
