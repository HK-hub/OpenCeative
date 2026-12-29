//! 内部遥测名称到 OpenTelemetry GenAI 语义约定的纯映射。
//!
//! 约定锚定 `open-telemetry/semantic-conventions-genai` 当前 main（Development
//! 状态）；升级约定只修改本模块，不污染埋点代码。映射同时执行属性脱敏：
//! 丢弃内容类键名、去除控制字符并截断超长值。

use crate::harness::telemetry::{ATTR_MODEL, ATTR_SESSION_ID, ATTR_TOOL, SpanAttributes, SpanSpec};

/// 内部 span 名：一轮 Agent turn。
pub const SPAN_TURN: &str = "turn";
/// 内部 span 名：一次模型调用。
pub const SPAN_MODEL_CALL: &str = "model.call";
/// 内部 span 名：一次工具执行。
pub const SPAN_TOOL_EXECUTE: &str = "tool.execute";

// 注：GenAI 约定的 span 类别（`gen_ai.client.inference`、`gen_ai.execute_tool`、
// `gen_ai.invoke_agent.internal`）体现在 `gen_ai.operation.name` 与 span 名称
// `{operation} {subject}` 上；wire 名称按约定不直接等于类别名。

/// GenAI 属性：操作名。
pub const ATTR_GEN_AI_OPERATION_NAME: &str = "gen_ai.operation.name";
/// GenAI 属性：provider 名称。
pub const ATTR_GEN_AI_PROVIDER_NAME: &str = "gen_ai.provider.name";
/// GenAI 属性：请求模型。
pub const ATTR_GEN_AI_REQUEST_MODEL: &str = "gen_ai.request.model";
/// GenAI 属性：会话/对话标识。
pub const ATTR_GEN_AI_CONVERSATION_ID: &str = "gen_ai.conversation.id";
/// GenAI 属性：工具名称。
pub const ATTR_GEN_AI_TOOL_NAME: &str = "gen_ai.tool.name";
/// GenAI 属性：token 模态。
pub const ATTR_GEN_AI_TOKEN_MODALITY: &str = "gen_ai.token.modality";
/// GenAI 属性：Agent 名称。
pub const ATTR_GEN_AI_AGENT_NAME: &str = "gen_ai.agent.name";
/// 稳定语义约定属性：错误类型。
pub const ATTR_ERROR_TYPE: &str = "error.type";

/// 推理操作名。
pub const OPERATION_CHAT: &str = "chat";
/// 工具执行操作名。
pub const OPERATION_EXECUTE_TOOL: &str = "execute_tool";
/// Agent 调用操作名。
pub const OPERATION_INVOKE_AGENT: &str = "invoke_agent";
/// 本项目的 Agent 名称（低基数）。
pub const AGENT_NAME: &str = "opencreative";
/// 默认 token 模态。
pub const TOKEN_MODALITY_TEXT: &str = "text";

/// GenAI 推理输入 token 指标。
pub const METRIC_GEN_AI_INPUT_TOKENS: &str = "gen_ai.client.inference.usage.input_tokens";
/// GenAI 推理输出 token 指标。
pub const METRIC_GEN_AI_OUTPUT_TOKENS: &str = "gen_ai.client.inference.usage.output_tokens";
/// GenAI 推理缓存读取 token 指标。
pub const METRIC_GEN_AI_CACHE_READ_TOKENS: &str =
    "gen_ai.client.inference.usage.cache_read.input_tokens";
/// GenAI 推理缓存写入 token 指标。
pub const METRIC_GEN_AI_CACHE_WRITE_TOKENS: &str =
    "gen_ai.client.inference.usage.cache_write.input_tokens";
/// GenAI 推理耗时直方图（秒）。
pub const METRIC_GEN_AI_INFERENCE_DURATION: &str = "gen_ai.client.inference.duration";
/// GenAI 工具执行耗时直方图（秒）。
pub const METRIC_GEN_AI_EXECUTE_TOOL_DURATION: &str = "gen_ai.execute_tool.duration";
/// GenAI Agent 调用耗时直方图（秒）。
pub const METRIC_GEN_AI_INVOKE_AGENT_DURATION: &str = "gen_ai.invoke_agent.duration";

/// 内部 token 输入指标名。
pub const METRIC_TOKENS_INPUT: &str = "tokens.input";
/// 内部 token 输出指标名。
pub const METRIC_TOKENS_OUTPUT: &str = "tokens.output";
/// 内部缓存读取指标名。
pub const METRIC_TOKENS_CACHE_READ: &str = "tokens.cache_read";
/// 内部缓存写入指标名。
pub const METRIC_TOKENS_CACHE_WRITE: &str = "tokens.cache_write";
/// 内部模型延迟指标名（毫秒）。
pub const METRIC_MODEL_LATENCY_MS: &str = "model.latency_ms";
/// 内部工具延迟指标名（毫秒）。
pub const METRIC_TOOL_LATENCY_MS: &str = "tool.latency_ms";
/// 内部 turn 延迟指标名（毫秒）。
pub const METRIC_TURN_LATENCY_MS: &str = "turn.latency_ms";

/// token 计数单位。
pub const UNIT_TOKENS: &str = "{token}";
/// 秒单位。
pub const UNIT_SECONDS: &str = "s";
/// 毫秒单位。
pub const UNIT_MILLISECONDS: &str = "ms";
/// 无量纲单位。
pub const UNIT_DIMENSIONLESS: &str = "1";

/// GenAI 推理耗时建议桶边界（秒，来自语义约定）。
pub const GENAI_DURATION_BUCKETS_SECONDS: &[f64] = &[
    0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0,
];

/// 属性值最大字符数。
pub const MAX_ATTRIBUTE_VALUE_CHARS: usize = 1_024;
/// 属性键最大字符数。
const MAX_ATTRIBUTE_KEY_CHARS: usize = 128;
/// `error.type` 最大字符数。
pub const MAX_ERROR_TYPE_CHARS: usize = 128;

/// 拒绝透传的属性键片段（按 `.`/`_`/`-` 分割后匹配，大小写不敏感）。
const DENIED_KEY_PARTS: [&str; 16] = [
    "content",
    "prompt",
    "prompts",
    "message",
    "messages",
    "argument",
    "arguments",
    "args",
    "result",
    "authorization",
    "cookie",
    "secret",
    "password",
    "token",
    "api_key",
    "apikey",
];

/// OTel span 类型（映射自内部 span 语义）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtelSpanKind {
    /// 客户端调用（模型推理）。
    Client,
    /// 进程内操作（turn、工具执行）。
    Internal,
}

/// 映射后的 span 计划。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtelSpanPlan {
    /// 映射后的 span 名称。
    pub name: String,
    /// span 类型。
    pub kind: OtelSpanKind,
    /// 脱敏后的属性集合。
    pub attributes: Vec<(String, String)>,
}

/// 映射后的指标计划。
#[derive(Debug, Clone, PartialEq)]
pub struct OtelMetricPlan {
    /// 映射后的指标名称。
    pub name: &'static str,
    /// 指标单位。
    pub unit: &'static str,
    /// 脱敏后的属性集合。
    pub attributes: Vec<(String, String)>,
    /// 数值缩放（毫秒→秒为 0.001）。
    pub scale: f64,
    /// 直方图桶边界；非直方图为 `None`。
    pub boundaries: Option<&'static [f64]>,
}

/// 把内部 span 规格映射为 OTel GenAI span 计划。
pub fn map_span(spec: &SpanSpec, provider_name: &str) -> OtelSpanPlan {
    match spec.name {
        SPAN_TURN => plan_turn(&spec.attributes),
        SPAN_MODEL_CALL => plan_model_call(&spec.attributes, provider_name),
        SPAN_TOOL_EXECUTE => plan_tool_execute(&spec.attributes),
        other => OtelSpanPlan {
            name: other.to_owned(),
            kind: OtelSpanKind::Internal,
            attributes: translate_attributes(&spec.attributes),
        },
    }
}

/// 把内部 counter 映射为 OTel 指标计划。
pub fn map_counter(
    metric: &'static str,
    attributes: &[(&str, &str)],
    provider_name: &str,
) -> OtelMetricPlan {
    let token_metric = match metric {
        METRIC_TOKENS_INPUT => Some(METRIC_GEN_AI_INPUT_TOKENS),
        METRIC_TOKENS_OUTPUT => Some(METRIC_GEN_AI_OUTPUT_TOKENS),
        METRIC_TOKENS_CACHE_READ => Some(METRIC_GEN_AI_CACHE_READ_TOKENS),
        METRIC_TOKENS_CACHE_WRITE => Some(METRIC_GEN_AI_CACHE_WRITE_TOKENS),
        _ => None,
    };
    let Some(name) = token_metric else {
        return OtelMetricPlan {
            name: metric,
            unit: UNIT_DIMENSIONLESS,
            attributes: translate_pairs(attributes),
            scale: 1.0,
            boundaries: None,
        };
    };
    let mut mapped = translate_pairs(attributes);
    mapped.push((
        ATTR_GEN_AI_OPERATION_NAME.to_owned(),
        OPERATION_CHAT.to_owned(),
    ));
    mapped.push((
        ATTR_GEN_AI_PROVIDER_NAME.to_owned(),
        sanitize_value(provider_name),
    ));
    mapped.push((
        ATTR_GEN_AI_TOKEN_MODALITY.to_owned(),
        TOKEN_MODALITY_TEXT.to_owned(),
    ));
    OtelMetricPlan {
        name,
        unit: UNIT_TOKENS,
        attributes: mapped,
        scale: 1.0,
        boundaries: None,
    }
}

/// 把毫秒级 histogram 映射为 OTel 指标计划（GenAI 耗时自动换算为秒）。
pub fn map_histogram_ms(
    metric: &'static str,
    attributes: &[(&str, &str)],
    provider_name: &str,
) -> OtelMetricPlan {
    match metric {
        METRIC_MODEL_LATENCY_MS => mapped_duration(
            METRIC_GEN_AI_INFERENCE_DURATION,
            OPERATION_CHAT,
            attributes,
            Some(provider_name),
        ),
        METRIC_TOOL_LATENCY_MS => mapped_duration(
            METRIC_GEN_AI_EXECUTE_TOOL_DURATION,
            OPERATION_EXECUTE_TOOL,
            attributes,
            None,
        ),
        METRIC_TURN_LATENCY_MS => mapped_duration(
            METRIC_GEN_AI_INVOKE_AGENT_DURATION,
            OPERATION_INVOKE_AGENT,
            attributes,
            None,
        ),
        _ => OtelMetricPlan {
            name: metric,
            unit: UNIT_MILLISECONDS,
            attributes: translate_pairs(attributes),
            scale: 1.0,
            boundaries: None,
        },
    }
}

/// 清理 `error.type`：去控制字符、裁剪空白并截断；空值回退为 `error`。
pub fn sanitize_error_type(code: &str) -> String {
    let cleaned: String = code
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_ERROR_TYPE_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "error".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn plan_turn(attributes: &SpanAttributes) -> OtelSpanPlan {
    let mut mapped = translate_attributes(attributes);
    mapped.push((
        ATTR_GEN_AI_OPERATION_NAME.to_owned(),
        OPERATION_INVOKE_AGENT.to_owned(),
    ));
    mapped.push((ATTR_GEN_AI_AGENT_NAME.to_owned(), AGENT_NAME.to_owned()));
    OtelSpanPlan {
        name: format!("{OPERATION_INVOKE_AGENT} {AGENT_NAME}"),
        kind: OtelSpanKind::Internal,
        attributes: mapped,
    }
}

fn plan_model_call(attributes: &SpanAttributes, provider_name: &str) -> OtelSpanPlan {
    let model = attributes
        .get(ATTR_MODEL)
        .map(|value| sanitize_value(value))
        .filter(|value| !value.is_empty());
    let name = match &model {
        Some(model) => format!("{OPERATION_CHAT} {model}"),
        None => OPERATION_CHAT.to_owned(),
    };
    let mut mapped = translate_attributes(attributes);
    mapped.push((
        ATTR_GEN_AI_OPERATION_NAME.to_owned(),
        OPERATION_CHAT.to_owned(),
    ));
    mapped.push((
        ATTR_GEN_AI_PROVIDER_NAME.to_owned(),
        sanitize_value(provider_name),
    ));
    OtelSpanPlan {
        name,
        kind: OtelSpanKind::Client,
        attributes: mapped,
    }
}

fn plan_tool_execute(attributes: &SpanAttributes) -> OtelSpanPlan {
    let tool = attributes
        .get(ATTR_TOOL)
        .map(|value| sanitize_value(value))
        .filter(|value| !value.is_empty());
    let name = match &tool {
        Some(tool) => format!("{OPERATION_EXECUTE_TOOL} {tool}"),
        None => OPERATION_EXECUTE_TOOL.to_owned(),
    };
    let mut mapped = translate_attributes(attributes);
    mapped.push((
        ATTR_GEN_AI_OPERATION_NAME.to_owned(),
        OPERATION_EXECUTE_TOOL.to_owned(),
    ));
    OtelSpanPlan {
        name,
        kind: OtelSpanKind::Internal,
        attributes: mapped,
    }
}

fn mapped_duration(
    name: &'static str,
    operation: &str,
    attributes: &[(&str, &str)],
    provider_name: Option<&str>,
) -> OtelMetricPlan {
    let mut mapped = translate_pairs(attributes);
    mapped.push((ATTR_GEN_AI_OPERATION_NAME.to_owned(), operation.to_owned()));
    if let Some(provider) = provider_name {
        mapped.push((
            ATTR_GEN_AI_PROVIDER_NAME.to_owned(),
            sanitize_value(provider),
        ));
    }
    OtelMetricPlan {
        name,
        unit: UNIT_SECONDS,
        attributes: mapped,
        scale: 0.001,
        boundaries: Some(GENAI_DURATION_BUCKETS_SECONDS),
    }
}

fn translate_attributes(attributes: &SpanAttributes) -> Vec<(String, String)> {
    attributes
        .iter()
        .filter_map(|(key, value)| translate_pair(key, value))
        .collect()
}

fn translate_pairs(attributes: &[(&str, &str)]) -> Vec<(String, String)> {
    attributes
        .iter()
        .filter_map(|(key, value)| translate_pair(key, value))
        .collect()
}

fn translate_pair(key: &str, value: &str) -> Option<(String, String)> {
    if is_denied_key(key) {
        return None;
    }
    let translated = match key {
        ATTR_MODEL => ATTR_GEN_AI_REQUEST_MODEL,
        ATTR_TOOL => ATTR_GEN_AI_TOOL_NAME,
        ATTR_SESSION_ID => ATTR_GEN_AI_CONVERSATION_ID,
        other => other,
    };
    let key = sanitize_key(translated)?;
    Some((key, sanitize_value(value)))
}

fn is_denied_key(key: &str) -> bool {
    let lowered = key.to_ascii_lowercase();
    lowered
        .split(['.', '_', '-'])
        .any(|part| DENIED_KEY_PARTS.contains(&part))
}

fn sanitize_key(key: &str) -> Option<String> {
    let cleaned: String = key
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_ATTRIBUTE_KEY_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn sanitize_value(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_ATTRIBUTE_VALUE_CHARS)
        .collect()
}
