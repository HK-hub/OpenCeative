//! 工具参数反序列化辅助。

use serde::de::DeserializeOwned;
use serde_json::Value;

use super::super::contract::ToolError;

pub(crate) fn parse_arguments<T: DeserializeOwned>(arguments: Value) -> Result<T, ToolError> {
    serde_json::from_value(arguments)
        .map_err(|error| ToolError::InvalidArguments(error.to_string()))
}
