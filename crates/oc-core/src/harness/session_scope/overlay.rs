//! 把配置中心解析结果中显式覆盖的字段按作用域深度叠加到基础设置上。
//!
//! 以 `HarnessSettings::default()` 为基准做 JSON 深度差分：只有解析结果中
//! **偏离代码默认值** 的叶子字段才覆盖基线；对象/映射按键递归合并，数组与
//! 标量整体替换。这样程序化基线（`SettingsOverrides`/自定义 `HarnessSettings`）
//! 在未被配置中心显式覆盖的子字段上不会被整段替换丢失。

use serde_json::Value;

use crate::harness::error::HarnessError;
use crate::harness::settings::HarnessSettings;

/// 仅用与代码默认值不同的叶子字段覆盖 `base`，保留调用方传入的自定义基线。
pub(super) fn overlay_explicit(
    base: &mut HarnessSettings,
    resolved: &HarnessSettings,
) -> Result<(), HarnessError> {
    let defaults = serde_json::to_value(HarnessSettings::default())
        .map_err(|error| HarnessError::Internal(format!("序列化默认设置失败：{error}")))?;
    let resolved = serde_json::to_value(resolved)
        .map_err(|error| HarnessError::Internal(format!("序列化作用域设置失败：{error}")))?;
    let mut merged = serde_json::to_value(&*base)
        .map_err(|error| HarnessError::Internal(format!("序列化基线设置失败：{error}")))?;
    overlay_value(&mut merged, &resolved, &defaults);
    *base = serde_json::from_value(merged)
        .map_err(|error| HarnessError::Internal(format!("反序列化叠加设置失败：{error}")))?;
    Ok(())
}

fn overlay_value(base: &mut Value, resolved: &Value, defaults: &Value) {
    let (Value::Object(base_object), Value::Object(resolved_object), Value::Object(default_object)) =
        (&mut *base, resolved, defaults)
    else {
        if resolved != defaults {
            *base = resolved.clone();
        }
        return;
    };
    for (key, resolved_value) in resolved_object {
        let default_value = default_object.get(key);
        if default_value == Some(resolved_value) {
            continue;
        }
        match (base_object.get_mut(key), default_value) {
            (Some(base_value), Some(default_child))
                if base_value.is_object()
                    && resolved_value.is_object()
                    && default_child.is_object() =>
            {
                overlay_value(base_value, resolved_value, default_child);
            }
            (Some(base_value), _) => *base_value = resolved_value.clone(),
            (None, _) => {
                base_object.insert(key.clone(), resolved_value.clone());
            }
        }
    }
}
