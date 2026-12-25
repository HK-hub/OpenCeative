//! 工具参数 JSON Schema 校验端口与默认实现。
//!
//! 默认校验器覆盖工具声明常用子集：`type`、`properties`、`required`、
//! `additionalProperties`、`items` 与 `enum`，保证模型产生的参数在执行前
//! 经过统一校验。

use serde_json::Value;

/// 工具参数 Schema 校验端口。
pub trait ToolSchemaValidator: Send + Sync {
    /// 校验参数；失败时返回人类可读原因。
    fn validate(&self, schema: &Value, arguments: &Value) -> Result<(), String>;
}

/// 默认 JSON Schema 子集校验器。
#[derive(Debug, Default, Clone, Copy)]
pub struct JsonSchemaValidator;

impl ToolSchemaValidator for JsonSchemaValidator {
    fn validate(&self, schema: &Value, arguments: &Value) -> Result<(), String> {
        validate_value(schema, arguments, "$")
    }
}

fn validate_value(schema: &Value, value: &Value, path: &str) -> Result<(), String> {
    if let Some(expected_type) = schema.get("type").and_then(Value::as_str) {
        let matches = match expected_type {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "integer" => value.is_i64() || value.is_u64(),
            "number" => value.is_number(),
            "boolean" => value.is_boolean(),
            "null" => value.is_null(),
            other => return Err(format!("不支持的 schema 类型：{other}")),
        };
        if !matches {
            return Err(format!("{path} 期望类型 {expected_type}，实际为 {value}"));
        }
    }
    if let Some(allowed) = schema.get("enum").and_then(Value::as_array)
        && !allowed.iter().any(|candidate| candidate == value)
    {
        return Err(format!("{path} 的值不在枚举范围内"));
    }
    match value {
        Value::Object(map) => {
            if let Some(required) = schema.get("required").and_then(Value::as_array) {
                for field in required.iter().filter_map(Value::as_str) {
                    if !map.contains_key(field) {
                        return Err(format!("{path} 缺少必填字段 {field}"));
                    }
                }
            }
            let properties = schema.get("properties").and_then(Value::as_object);
            if schema.get("additionalProperties") == Some(&Value::Bool(false)) {
                for key in map.keys() {
                    if !properties.is_some_and(|properties| properties.contains_key(key)) {
                        return Err(format!("{path} 不允许额外字段 {key}"));
                    }
                }
            }
            if let Some(properties) = properties {
                for (key, sub_schema) in properties {
                    if let Some(sub_value) = map.get(key) {
                        validate_value(sub_schema, sub_value, &format!("{path}.{key}"))?;
                    }
                }
            }
        }
        Value::Array(items) => {
            if let Some(item_schema) = schema.get("items") {
                for (index, item) in items.iter().enumerate() {
                    validate_value(item_schema, item, &format!("{path}[{index}]"))?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{JsonSchemaValidator, ToolSchemaValidator};

    #[test]
    fn validator_checks_required_additional_and_nested_types() {
        let schema = json!({
            "type": "object",
            "properties": {
                "path": {"type": "string"},
                "options": {
                    "type": "object",
                    "properties": {"limit": {"type": "integer"}},
                    "required": ["limit"],
                    "additionalProperties": false
                }
            },
            "required": ["path"],
            "additionalProperties": false
        });
        let validator = JsonSchemaValidator;
        assert!(
            validator
                .validate(&schema, &json!({"path": "a.txt"}))
                .is_ok()
        );
        assert!(
            validator
                .validate(&schema, &json!({"path": "a.txt", "extra": 1}))
                .is_err()
        );
        assert!(validator.validate(&schema, &json!({})).is_err());
        assert!(
            validator
                .validate(
                    &schema,
                    &json!({"path": "a.txt", "options": {"limit": "x"}})
                )
                .is_err()
        );
    }
}
