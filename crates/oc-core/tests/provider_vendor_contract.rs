//! 真实厂商契约测试（显式 opt-in，普通 CI 永不运行）。
//!
//! 运行示例：
//! `OPENAI_API_KEY=... OPENAI_MODEL=gpt-4o-mini cargo test --test provider_vendor_contract -- --ignored`
//!
//! 三协议分别验证文本、结构化输出、工具调用、reasoning 透传、错误分类与取消。

use oc_core::harness::{
    AnthropicConfig, AnthropicMessagesProvider, ChatMessage, ChatProvider, ChatRequest,
    ChatResponse, OpenAiChatConfig, OpenAiChatProvider, OpenAiResponsesConfig,
    OpenAiResponsesProvider, ProviderError, ProviderErrorKind, StructuredOutputSpec,
    ToolDefinition,
};
use serde_json::{Value, json};
use tokio::sync::watch;

const ENV_OPENAI_KEY: &str = "OPENAI_API_KEY";
const ENV_OPENAI_BASE_URL: &str = "OPENAI_BASE_URL";
const ENV_OPENAI_MODEL: &str = "OPENAI_MODEL";
const ENV_OPENAI_RESPONSES_MODEL: &str = "OPENAI_RESPONSES_MODEL";
const ENV_OPENAI_CHAT_REASONING_MODEL: &str = "OPENAI_CHAT_REASONING_MODEL";
const ENV_OPENAI_RESPONSES_REASONING_MODEL: &str = "OPENAI_RESPONSES_REASONING_MODEL";
const ENV_ANTHROPIC_KEY: &str = "ANTHROPIC_API_KEY";
const ENV_ANTHROPIC_BASE_URL: &str = "ANTHROPIC_BASE_URL";
const ENV_ANTHROPIC_MODEL: &str = "ANTHROPIC_MODEL";
const ENV_ANTHROPIC_REASONING_MODEL: &str = "ANTHROPIC_REASONING_MODEL";
const ENV_EXPECT_REASONING: &str = "VENDOR_EXPECT_REASONING";
const INVALID_MODEL: &str = "opencreative-nonexistent-model";
const TOOL_NAME: &str = "lookup_weather";

fn required_env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("真实厂商契约测试需要环境变量 {name}"))
}

fn optional_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

fn expect_reasoning() -> bool {
    optional_env(ENV_EXPECT_REASONING).is_some_and(|value| value == "1" || value == "true")
}

fn cancelled() -> watch::Receiver<bool> {
    let (_tx, rx) = watch::channel(true);
    rx
}

fn active() -> watch::Receiver<bool> {
    let (_tx, rx) = watch::channel(false);
    rx
}

fn structured_spec() -> StructuredOutputSpec {
    StructuredOutputSpec::strict(
        "vendor_contract_answer",
        json!({
            "type": "object",
            "properties": {"answer": {"type": "integer"}},
            "required": ["answer"],
            "additionalProperties": false
        }),
    )
}

fn weather_tool() -> ToolDefinition {
    ToolDefinition {
        name: TOOL_NAME.to_owned(),
        description: "Look up current weather for a city".to_owned(),
        parameters: json!({
            "type": "object",
            "properties": {"city": {"type": "string"}},
            "required": ["city"],
            "additionalProperties": false
        }),
    }
}

fn text_request(model: &str, prompt: &str) -> ChatRequest {
    ChatRequest {
        model: model.to_owned(),
        messages: vec![ChatMessage::user(prompt)],
        tools: Vec::new(),
        structured_output: None,
        prompt_cache: None,
        max_output_tokens: None,
        reasoning_effort: None,
    }
}

fn tool_request(model: &str) -> ChatRequest {
    ChatRequest {
        model: model.to_owned(),
        messages: vec![ChatMessage::user(
            "Call lookup_weather for Paris. You must use the tool instead of answering directly.",
        )],
        tools: vec![weather_tool()],
        structured_output: None,
        prompt_cache: None,
        max_output_tokens: None,
        reasoning_effort: None,
    }
}

fn reasoning_request(model: &str) -> ChatRequest {
    ChatRequest {
        model: model.to_owned(),
        messages: vec![ChatMessage::user(
            "Think step by step about 17 * 23, then reply with only the integer result.",
        )],
        tools: Vec::new(),
        structured_output: None,
        prompt_cache: None,
        max_output_tokens: None,
        reasoning_effort: None,
    }
}

fn structured_request(model: &str) -> ChatRequest {
    ChatRequest {
        model: model.to_owned(),
        messages: vec![ChatMessage::user(
            "Return exactly one JSON object with integer field answer equal to 42.",
        )],
        tools: Vec::new(),
        structured_output: Some(structured_spec()),
        prompt_cache: None,
        max_output_tokens: None,
        reasoning_effort: None,
    }
}

async fn assert_tool_call(provider: &dyn ChatProvider, model: &str) {
    let response = provider
        .complete(tool_request(model), active())
        .await
        .expect("工具调用请求应成功");
    assert!(
        !response.tool_calls.is_empty(),
        "模型应返回工具调用，实际内容：{:?}",
        response.content
    );
    assert_eq!(response.tool_calls[0].name, TOOL_NAME);
    let arguments: Value =
        serde_json::from_str(&response.tool_calls[0].arguments).expect("工具参数应是 JSON");
    assert!(arguments.get("city").is_some(), "工具参数应包含 city");
}

async fn reasoning_response(provider: &dyn ChatProvider, model: &str) -> ChatResponse {
    let response = provider
        .complete(reasoning_request(model), active())
        .await
        .expect("reasoning 请求应成功");
    let content = response.content.as_deref().unwrap_or_default();
    assert!(!content.trim().is_empty(), "模型应返回最终文本");
    if expect_reasoning() {
        assert!(!response.reasoning.is_empty(), "模型应返回 reasoning");
    }
    for block in &response.reasoning {
        assert!(
            !block.text.is_empty()
                || block.signature.is_some()
                || block.encrypted_content.is_some(),
            "reasoning 块不能完全为空"
        );
    }
    response
}

async fn assert_invalid_model_error(provider: &dyn ChatProvider) {
    let error = provider
        .complete(text_request(INVALID_MODEL, "hi"), active())
        .await
        .expect_err("非法模型必须失败");
    assert!(
        matches!(
            error.kind(),
            ProviderErrorKind::Auth
                | ProviderErrorKind::InvalidRequest
                | ProviderErrorKind::Protocol
        ),
        "非法模型错误分类不合理：{error:?}"
    );
}

async fn assert_pre_cancel(provider: &dyn ChatProvider, model: &str) {
    let error = provider
        .complete(text_request(model, "hi"), cancelled())
        .await
        .expect_err("预取消必须失败");
    assert!(matches!(error, ProviderError::Cancelled));
}

async fn assert_reasoning_history(
    provider: &dyn ChatProvider,
    model: &str,
    reasoning: &ChatResponse,
) {
    if reasoning.reasoning.is_empty() {
        eprintln!("当前模型未返回 reasoning，跳过 reasoning 历史回传验证");
        return;
    }
    let request = ChatRequest {
        model: model.to_owned(),
        messages: vec![
            ChatMessage::user("Think briefly about the number 42."),
            ChatMessage::assistant_with_reasoning(
                reasoning.content.clone(),
                Vec::new(),
                reasoning.reasoning.clone(),
            ),
            ChatMessage::user("Reply with only the number."),
        ],
        tools: Vec::new(),
        structured_output: None,
        prompt_cache: None,
        max_output_tokens: None,
        reasoning_effort: None,
    };
    provider
        .complete(request, active())
        .await
        .expect("携带厂商 reasoning 历史的请求应成功");
}

async fn run_provider_contract(
    provider: &dyn ChatProvider,
    model: &str,
    reasoning_model: &str,
) -> ChatResponse {
    let text = provider
        .complete(
            text_request(model, "Reply with exactly one word: ready"),
            active(),
        )
        .await
        .expect("文本请求应成功");
    assert!(!text.content.unwrap_or_default().trim().is_empty());
    assert!(
        text.usage.input_tokens > 0 && text.usage.output_tokens > 0,
        "真实 Provider 应报告 usage"
    );

    let structured = provider
        .complete(structured_request(model), active())
        .await
        .expect("结构化输出请求应成功");
    assert_eq!(structured.structured_output, Some(json!({"answer": 42})));

    assert_tool_call(provider, model).await;
    let reasoning = reasoning_response(provider, reasoning_model).await;
    assert_invalid_model_error(provider).await;
    assert_pre_cancel(provider, model).await;
    reasoning
}

#[tokio::test]
#[ignore = "需要真实 OpenAI Chat 凭据；显式运行 --ignored"]
async fn real_openai_chat_contract() {
    let api_key = required_env(ENV_OPENAI_KEY);
    let model = required_env(ENV_OPENAI_MODEL);
    let reasoning_model =
        optional_env(ENV_OPENAI_CHAT_REASONING_MODEL).unwrap_or_else(|| model.clone());
    let mut config = OpenAiChatConfig::new(api_key);
    if let Some(base_url) = optional_env(ENV_OPENAI_BASE_URL) {
        config = config.with_base_url(base_url);
    }
    let provider = OpenAiChatProvider::new(config).expect("创建 OpenAI Chat 适配器");
    let reasoning = run_provider_contract(&provider, &model, &reasoning_model).await;
    assert_reasoning_history(&provider, &reasoning_model, &reasoning).await;
}

#[tokio::test]
#[ignore = "需要真实 OpenAI Responses 凭据；显式运行 --ignored"]
async fn real_openai_responses_contract() {
    let api_key = required_env(ENV_OPENAI_KEY);
    let model = optional_env(ENV_OPENAI_RESPONSES_MODEL)
        .or_else(|| optional_env(ENV_OPENAI_MODEL))
        .unwrap_or_else(|| panic!("需要 {ENV_OPENAI_RESPONSES_MODEL} 或 {ENV_OPENAI_MODEL}"));
    let reasoning_model =
        optional_env(ENV_OPENAI_RESPONSES_REASONING_MODEL).unwrap_or_else(|| model.clone());
    let mut config = OpenAiResponsesConfig::new(api_key);
    if let Some(base_url) = optional_env(ENV_OPENAI_BASE_URL) {
        config = config.with_base_url(base_url);
    }
    let provider = OpenAiResponsesProvider::new(config).expect("创建 OpenAI Responses 适配器");
    let reasoning = run_provider_contract(&provider, &model, &reasoning_model).await;
    assert_reasoning_history(&provider, &reasoning_model, &reasoning).await;
}

#[tokio::test]
#[ignore = "需要真实 Anthropic 凭据；显式运行 --ignored"]
async fn real_anthropic_contract() {
    let api_key = required_env(ENV_ANTHROPIC_KEY);
    let model = required_env(ENV_ANTHROPIC_MODEL);
    let reasoning_model =
        optional_env(ENV_ANTHROPIC_REASONING_MODEL).unwrap_or_else(|| model.clone());
    let mut config = AnthropicConfig::new(api_key);
    if let Some(base_url) = optional_env(ENV_ANTHROPIC_BASE_URL) {
        config = config.with_base_url(base_url);
    }
    let provider = AnthropicMessagesProvider::new(config).expect("创建 Anthropic 适配器");
    let reasoning = run_provider_contract(&provider, &model, &reasoning_model).await;
    assert_reasoning_history(&provider, &reasoning_model, &reasoning).await;
}

#[test]
#[ignore = "仅用于手工核对契约测试辅助函数的错误提示"]
fn vendor_contract_env_helper_reports_missing_name() {
    if optional_env("OPENCREATIVE_ALWAYS_MISSING_VENDOR_ENV").is_none() {
        let message =
            std::panic::catch_unwind(|| required_env("OPENCREATIVE_ALWAYS_MISSING_VENDOR_ENV"))
                .expect_err("缺失环境变量应 panic");
        let text = message
            .downcast_ref::<String>()
            .map(String::as_str)
            .unwrap_or_default();
        assert!(text.contains("OPENCREATIVE_ALWAYS_MISSING_VENDOR_ENV"));
    }
}
