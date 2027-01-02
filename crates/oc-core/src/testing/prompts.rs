//! 系统提示词体系白盒测试：内置模板、变量渲染、身份区块与覆盖优先级。

use crate::harness::prompts::{
    IDENTITY_HEADER, PromptAssembler, PromptAssemblyInput, PromptCategory, PromptSettings,
    PromptTemplate, PromptVariables, TemplatePromptAssembler, builtin_registry, compose,
    format_utc_date, render_template,
};
use crate::harness::provider::ToolDefinition;
use crate::harness::settings::HarnessSettings;
use crate::harness::skills::SkillMetadata;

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
    let template = PromptTemplate {
        id: "synthetic".to_owned(),
        name: "合成模板".to_owned(),
        description: String::new(),
        category: PromptCategory::Code,
        body: "工作区 {{workspace}}，平台 {{platform}}，日期 {{date}}。".to_owned(),
    };
    let rendered = render_template(&template, &variables(""));
    assert!(rendered.contains("D:/ws"));
    assert!(rendered.contains("windows"));
    assert!(rendered.contains("2026-12-28"));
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
    assert!(rendered.contains("设计智能体"));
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
    assert!(rendered.contains("编码智能体"));
}

fn sample_input() -> PromptAssemblyInput {
    PromptAssemblyInput {
        session_id: "session-1".to_owned(),
        mode: "code".to_owned(),
        identity: "# 身份与角色\n\n编码智能体".to_owned(),
        style_template: "code".to_owned(),
        assembly_template: "{{identity}}\n\n{{style}}\n\n{{tools}}\n\n{{skills}}\n\n{{project_instructions}}\n\n{{workspace}}\n\n{{platform}}\n\n{{user_identity}}".to_owned(),
        user_identity: "偏好中文注释".to_owned(),
        workspace: "D:/ws".to_owned(),
        additional_dirs: Vec::new(),
        platform: "windows".to_owned(),
        shell: "pwsh".to_owned(),
        date: "2026-12-30".to_owned(),
        git_branch: Some("main".to_owned()),
        git_dirty: Some(false),
        tools: vec![ToolDefinition {
            name: "read_file".to_owned(),
            description: "读取文件".to_owned(),
            parameters: serde_json::json!({"type": "object"}),
        }],
        deferred_tool_count: 0,
        skills: vec![SkillMetadata {
            name: "review".to_owned(),
            description: "代码审查流程".to_owned(),
            scope: crate::harness::skills::SkillScope::Project,
            dir: std::path::PathBuf::from("D:/ws/.opencreative/skills/review"),
            entry_file: std::path::PathBuf::from("D:/ws/.opencreative/skills/review/SKILL.md"),
            allowed_tools: Vec::new(),
            metadata: std::collections::BTreeMap::new(),
            license: None,
            compatibility: None,
            model: None,
            disable_model_invocation: false,
        }],
        omitted_skills: 0,
        project_instructions: Some(crate::harness::context::ProjectInstructions {
            documents: vec![crate::harness::context::InstructionDocument {
                path: "D:/ws/AGENTS.md".to_owned(),
                content: "仓库约定：回答保持简洁".to_owned(),
                truncated: false,
            }],
        }),
    }
}

#[test]
fn prompt_assembly_renders_sections_in_template_order() {
    let assembler = TemplatePromptAssembler::new();
    let output = assembler.assemble(&sample_input());
    let names: Vec<&str> = output
        .sections
        .iter()
        .map(|section| section.name.as_str())
        .collect();
    assert_eq!(
        names,
        vec![
            "identity",
            "style",
            "tools",
            "skills",
            "project_instructions",
            "workspace",
            "platform",
            "user_identity"
        ]
    );
    assert!(output.system_prompt.contains("编码智能体"));
    assert!(output.system_prompt.contains("`read_file`"));
    assert!(output.system_prompt.contains("review"));
    assert!(output.system_prompt.contains("仓库约定：回答保持简洁"));
    assert!(output.system_prompt.contains("D:/ws"));
    assert!(output.system_prompt.contains("main"));
    assert!(output.system_prompt.contains("pwsh"));
    assert!(output.system_prompt.contains(IDENTITY_HEADER));
    assert!(!output.system_prompt.contains("{{workspace}}"));
}

#[test]
fn prompt_assembly_does_not_expand_placeholders_inside_section_values() {
    let mut input = sample_input();
    input.identity = "身份中故意包含 {{tools}} 文本".to_owned();
    let output = TemplatePromptAssembler::new().assemble(&input);
    assert!(
        output
            .system_prompt
            .contains("身份中故意包含 {{tools}} 文本"),
        "section 值不得被二次展开：{}",
        output.system_prompt
    );
}

#[test]
fn prompt_assembly_recomputes_when_tools_change() {
    let assembler = TemplatePromptAssembler::new();
    let mut input = sample_input();
    let first = assembler.assemble(&input);
    input.tools.push(ToolDefinition {
        name: "ask_user_question".to_owned(),
        description: "向用户提问".to_owned(),
        parameters: serde_json::json!({"type": "object"}),
    });
    let second = assembler.assemble(&input);
    assert!(!first.system_prompt.contains("ask_user_question"));
    assert!(second.system_prompt.contains("ask_user_question"));
    let tools_trace = second
        .sections
        .iter()
        .find(|section| section.name == "tools")
        .expect("tools section");
    assert!(tools_trace.chars > 0);
}

#[test]
fn prompt_settings_validate_rejects_bad_entries() {
    let mut settings = PromptSettings::default();
    settings
        .identities
        .insert("code".to_owned(), "   ".to_owned());
    assert!(settings.validate().is_err());

    let mut settings = PromptSettings::default();
    settings
        .assembly_templates
        .insert("work".to_owned(), "{{unknown_section}}".to_owned());
    assert!(settings.validate().is_err());

    let mut settings = PromptSettings::default();
    settings.identities.remove("design");
    assert!(settings.validate().is_err());
}

#[test]
fn prompt_settings_unknown_mode_falls_back_to_custom_general() {
    let mut settings = PromptSettings::default();
    settings
        .identities
        .insert("general".to_owned(), "自定义通用身份".to_owned());
    assert_eq!(settings.identity("missing-mode"), "自定义通用身份");
}
