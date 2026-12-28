//! 系统提示词体系白盒测试：内置模板、变量渲染、身份区块与覆盖优先级。

use crate::harness::prompts::{
    IDENTITY_HEADER, PromptCategory, PromptVariables, builtin_registry, compose, format_utc_date,
    render_template,
};
use crate::harness::settings::HarnessSettings;

fn variables(identity: &str) -> PromptVariables {
    PromptVariables {
        workspace: "D:/ws".to_owned(),
        platform: "windows".to_owned(),
        identity: identity.to_owned(),
        date: "2026-12-28".to_owned(),
    }
}

#[test]
fn builtin_registry_contains_all_role_and_reference_templates() {
    let registry = builtin_registry();
    let ids: Vec<&str> = registry.list().iter().map(|t| t.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "claude-code",
            "code",
            "codex",
            "design",
            "general",
            "opencode",
            "work"
        ]
    );
    assert_eq!(
        registry.list_by_category(PromptCategory::Code).len(),
        4,
        "编码类应有 code/claude-code/codex/opencode 四个变体"
    );
    assert!(registry.get("missing").is_none());
}

#[test]
fn reference_templates_carry_distinctive_sections() {
    let registry = builtin_registry();
    let claude = registry.get("claude-code").expect("存在 claude-code");
    assert!(claude.body.contains("You are Claude Code"));
    assert!(claude.body.contains("## Harness"));
    let codex = registry.get("codex").expect("存在 codex");
    assert!(codex.body.contains("You are Codex"));
    assert!(
        codex.body.contains("{{identity}}"),
        "Codex 保留 identity 插槽"
    );
    let opencode = registry.get("opencode").expect("存在 opencode");
    assert!(opencode.body.contains("OpenCode"));
    assert!(opencode.body.contains("${OPENCODE_TOOL_GUIDANCE}"));
}

#[test]
fn date_placeholder_is_replaced() {
    let registry = builtin_registry();
    let claude = registry.get("claude-code").expect("存在 claude-code");
    let rendered = render_template(claude, &variables(""));
    assert!(rendered.contains("2026-12-28"));
    assert!(!rendered.contains("{{date}}"));
}

#[test]
fn utc_date_formats_epoch_and_known_dates() {
    assert_eq!(format_utc_date(0), "1970-01-01");
    assert_eq!(format_utc_date(1_798_416_000), "2026-12-28");
}

#[test]
fn render_template_replaces_workspace_and_platform() {
    let registry = builtin_registry();
    let code = registry.get("code").expect("存在 code 模板");
    let rendered = render_template(code, &variables(""));
    assert!(rendered.contains("D:/ws"));
    assert!(rendered.contains("windows"));
    assert!(!rendered.contains("{{workspace}}"));
    assert!(!rendered.contains("{{platform}}"));
}

#[test]
fn compose_appends_identity_block_after_template_body() {
    let registry = builtin_registry();
    let code = registry.get("code").expect("存在 code 模板");
    let rendered = compose(code, &variables("我是后端工程师，偏好中文注释"));
    assert!(rendered.contains(IDENTITY_HEADER));
    assert!(rendered.contains("我是后端工程师"));
    let header_index = rendered.find(IDENTITY_HEADER).expect("含身份区块");
    let body_index = rendered.find("## 工作方式").expect("含模板正文");
    assert!(body_index < header_index, "身份区块必须在模板正文之后");
}

#[test]
fn empty_identity_does_not_append_header() {
    let registry = builtin_registry();
    let work = registry.get("work").expect("存在 work 模板");
    let rendered = compose(work, &variables("   "));
    assert!(!rendered.contains(IDENTITY_HEADER));
}

#[test]
fn settings_render_prefers_explicit_override() {
    let mut settings = HarnessSettings {
        prompt_template: "design".to_owned(),
        identity_prompt: "偏好简洁设计".to_owned(),
        ..HarnessSettings::default()
    };
    let rendered = settings.render_system_prompt("/tmp/ws");
    assert!(rendered.contains("设计助手"));
    assert!(rendered.contains("偏好简洁设计"));

    settings.prompt_override = Some("仅从此句".to_owned());
    assert_eq!(settings.render_system_prompt("/tmp/ws"), "仅从此句");
}

#[test]
fn unknown_template_falls_back_to_default_code() {
    let settings = HarnessSettings {
        prompt_template: "does-not-exist".to_owned(),
        ..HarnessSettings::default()
    };
    let rendered = settings.render_system_prompt("/tmp/ws");
    assert!(rendered.contains("编码助手"));
}
