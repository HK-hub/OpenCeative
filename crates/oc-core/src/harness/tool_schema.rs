//! 工具参数 JSON Schema 校验端口与基于 `jsonschema` 的默认实现。
//!
//! 协议字段、`$ref`、组合关键字与格式校验全部交给成熟 JSON Schema 库，
//! 本项目只提供端口与中文诊断前缀，避免维护自研子集校验器。

use serde_json::Value;

/// 工具参数 Schema 校验端口。
pub trait ToolSchemaValidator: Send + Sync {
    /// 校验参数；失败时返回人类可读原因。
    fn validate(&self, schema: &Value, arguments: &Value) -> Result<(), String>;
}

/// 基于 `jsonschema` 的默认 JSON Schema 校验器。
///
/// 支持 Draft 2020-12/2019-09/7/6/4、`$ref`、`oneOf`/`anyOf`/`allOf`、
/// 数值/字符串约束与 `additionalProperties`；工具声明自身非法时返回
/// schema 编译错误。
#[derive(Debug, Default, Clone, Copy)]
pub struct JsonSchemaValidator;

impl ToolSchemaValidator for JsonSchemaValidator {
    fn validate(&self, schema: &Value, arguments: &Value) -> Result<(), String> {
        let validator = jsonschema::validator_for(schema)
            .map_err(|error| format!("工具 schema 无效：{error}"))?;
        validator.validate(arguments).map_err(|error| {
            let location = error.instance_path();
            if location.as_str().is_empty() {
                format!("参数不符合 schema：{error}")
            } else {
                format!("参数不符合 schema（{location}）：{error}")
            }
        })
    }
}
