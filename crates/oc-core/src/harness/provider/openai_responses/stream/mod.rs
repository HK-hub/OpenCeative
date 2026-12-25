//! OpenAI Responses SSE 事件流解析。

mod decode;
mod parser;
mod reasoning;

pub(crate) use parser::ResponsesParser;
