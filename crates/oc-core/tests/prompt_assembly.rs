//! 系统提示词分节装配集成测试：模式身份、工具/Skill/工作区/平台/项目指令、配置覆盖与预览。

mod common;

use std::fs;
use std::sync::Arc;

use common::harness_support::final_response;
use common::{TEST_AUTH_TOKEN, initialized_state, temp_root};
use oc_core::config_system::{
    ConfigService, ConfigWrite, KEY_HARNESS_IDENTITY_PROMPT, KEY_PROMPT_ASSEMBLY_DESIGN,
    KEY_PROMPT_IDENTITY_DESIGN,
};
use oc_core::harness::prompts::{PromptAssembler, PromptAssemblyInput, TemplatePromptAssembler};
use oc_core::harness::skills::SKILL_INDEX_HEADER;
use oc_core::harness::skills::{SkillMetadata, SkillScope};
use oc_core::harness::{
    AutoApprovalGateway, ChatProvider, ChatRole, Harness, HarnessSettings, MockProvider,
    StateMachineAgentLoop,
};
use oc_core::{CoreService, SqliteDatabase};
use oc_protocol::{
    ApprovalDecision, CreateSessionParams, JsonRpcErrorCode, PromptPreviewParams,
    PromptPreviewResult, RequestId, RpcRequest, RpcResponse, TurnStartParams, TurnStartResult,
    methods,
};
use serde_json::json;

#[test]
fn prompt_renders_omitted_skill_and_deferred_tool_hints() {
    let input = PromptAssemblyInput {
        session_id: "prompt-hints".to_owned(),
        mode: "code".to_owned(),
        identity: "身份".to_owned(),
        style_template: "code".to_owned(),
        assembly_template: "{{identity}}\n\n{{tools}}\n\n{{skills}}".to_owned(),
        user_identity: String::new(),
        workspace: "D:/ws".to_owned(),
        additional_dirs: Vec::new(),
        platform: "windows".to_owned(),
        shell: "pwsh".to_owned(),
        date: "2026-12-30".to_owned(),
        git_branch: None,
        git_dirty: None,
        tools: vec![oc_core::harness::ToolDefinition {
            name: oc_protocol::tools::TOOL_SEARCH.to_owned(),
            description: "搜索延迟工具".to_owned(),
            parameters: json!({"type": "object"}),
        }],
        deferred_tool_count: 3,
        skills: vec![SkillMetadata {
            name: "deploy".to_owned(),
            description: "部署流程".to_owned(),
            scope: SkillScope::Project,
            dir: "D:/ws/.opencreative/skills/deploy".into(),
            entry_file: "D:/ws/.opencreative/skills/deploy/SKILL.md".into(),
            allowed_tools: Vec::new(),
            metadata: Default::default(),
            license: None,
            compatibility: None,
            model: None,
            disable_model_invocation: false,
        }],
        omitted_skills: 2,
        project_instructions: None,
    };
    let rendered = TemplatePromptAssembler::new()
        .assemble(&input)
        .system_prompt;
    assert!(rendered.contains("另有 3 个延迟工具未列出"), "{rendered}");
    assert!(
        rendered.contains(oc_protocol::tools::TOOL_SEARCH),
        "{rendered}"
    );
    assert!(
        rendered.contains("另有 2 个技能因索引预算未列出"),
        "{rendered}"
    );
    assert!(
        rendered.contains(oc_protocol::tools::SKILL_SEARCH),
        "{rendered}"
    );
}

fn system_text(messages: &[oc_core::harness::ChatMessage]) -> String {
    messages
        .iter()
        .filter(|message| message.role == ChatRole::System)
        .filter_map(|message| message.text())
        .collect::<Vec<_>>()
        .join("\n")
}

async fn setup_design_session(root: &std::path::Path) -> (oc_core::Repositories, String) {
    let project_dir = root.join("project");
    fs::create_dir_all(
        project_dir
            .join(".opencreative")
            .join("skills")
            .join("review"),
    )
    .expect("创建技能目录");
    fs::write(project_dir.join("AGENTS.md"), "仓库约定：回答保持简洁").expect("写入项目指令");
    fs::write(
        project_dir
            .join(".opencreative")
            .join("skills")
            .join("review")
            .join("SKILL.md"),
        "---\nname: review\ndescription: 结构化代码审查\n---\n\n审查步骤。\n",
    )
    .expect("写入技能");
    let database = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("打开数据库");
    let repositories = database.repositories();
    let project = repositories
        .projects
        .add_project(
            project_dir.to_string_lossy().into_owned(),
            "prompt-assembly".to_owned(),
        )
        .await
        .expect("注册项目");
    let session = repositories
        .sessions
        .create_session(CreateSessionParams {
            project_id: project.id,
            title: "design".to_owned(),
            mode: Some("design".to_owned()),
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建会话");
    (repositories, session.id)
}

#[tokio::test]
async fn turn_assembles_mode_prompt_sections_without_duplicates() {
    let root = temp_root("oc-prompt-assembly-turn");
    let (repositories, session_id) = setup_design_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let settings = HarnessSettings {
        identity_prompt: "用户偏好中文注释".to_owned(),
        ..HarnessSettings::default()
    };
    let harness = Harness::new(
        &repositories,
        provider_dyn,
        settings,
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "请给出设计建议".to_owned(), cancel_rx)
        .await
        .expect("turn 完成");

    let request = provider
        .recorded_requests()
        .into_iter()
        .next()
        .expect("模型请求");
    let system = system_text(&request.messages);
    let workspace = fs::canonicalize(root.join("project")).expect("规范化工作区路径");
    let workspace_text = workspace.to_string_lossy();
    assert!(system.contains("设计智能体"), "{system}");
    assert!(system.contains(workspace_text.as_ref()), "{system}");
    assert!(system.contains("操作系统："), "{system}");
    assert!(system.contains("终端 shell："), "{system}");
    assert!(system.contains("用户偏好中文注释"), "{system}");
    assert!(system.contains("# 可用工具"), "{system}");
    assert!(system.contains("`write_file`"), "{system}");
    assert!(system.contains(SKILL_INDEX_HEADER), "{system}");
    assert!(system.contains("review"), "{system}");
    assert!(system.contains("仓库约定：回答保持简洁"), "{system}");
    assert_eq!(
        system.matches("当前运行环境").count(),
        1,
        "环境不得重复注入"
    );
    assert_eq!(
        system.matches("项目与仓库约定").count(),
        1,
        "项目指令不得重复注入"
    );
    assert_eq!(
        system.matches(SKILL_INDEX_HEADER).count(),
        1,
        "Skill 索引不得重复注入"
    );
    assert!(!system.contains("{{"), "不得残留未替换占位符");
}

async fn call_rpc(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    method: &str,
    params: &impl serde::Serialize,
) -> RpcResponse {
    let params = serde_json::to_value(params).expect("序列化参数");
    service
        .handle(
            state,
            RpcRequest::from_params(RequestId::Integer(id), method, &params).expect("构造请求"),
        )
        .await
}

#[tokio::test]
async fn configured_identity_and_template_drive_turn_and_preview() {
    let root = temp_root("oc-prompt-config");
    let (repositories, session_id) = setup_design_session(&root).await;
    let config = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(oc_core::config_system::DefaultConfigValidator),
    );
    for (key, value) in [
        (KEY_PROMPT_IDENTITY_DESIGN, json!("自定义设计身份XYZ")),
        (
            KEY_PROMPT_ASSEMBLY_DESIGN,
            json!("{{identity}}\n\n{{platform}}\n\n{{user_identity}}"),
        ),
        (KEY_HARNESS_IDENTITY_PROMPT, json!("用户身份ABC")),
    ] {
        config
            .set(ConfigWrite {
                config_key: key.to_owned(),
                scope_type: oc_core::ConfigScopeType::User,
                scope_id: String::new(),
                value,
                expected_version: None,
                actor: "test".to_owned(),
                reason: None,
            })
            .await
            .expect("写入 Prompt 配置");
    }
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        provider.clone(),
    )
    .expect("CoreService");
    service.reload_settings().await.expect("热重载设置");

    let mut state = initialized_state(&service).await;

    let preview_params = PromptPreviewParams {
        template_id: "code".to_owned(),
        workspace: root.join("project").to_string_lossy().into_owned(),
        identity: Some("预览身份DEF".to_owned()),
        mode: Some("design".to_owned()),
    };
    let preview = call_rpc(
        &service,
        &mut state,
        3,
        methods::PROMPT_PREVIEW,
        &preview_params,
    )
    .await;
    assert!(preview.error.is_none(), "{preview:?}");
    let preview: PromptPreviewResult =
        serde_json::from_value(preview.result.expect("预览结果")).expect("解析预览");
    assert!(
        preview.rendered.contains("自定义设计身份XYZ"),
        "{}",
        preview.rendered
    );
    assert!(
        preview.rendered.contains("预览身份DEF"),
        "{}",
        preview.rendered
    );
    assert!(
        preview.rendered.contains("当前运行环境"),
        "{}",
        preview.rendered
    );
    assert!(
        !preview.rendered.contains("# 可用工具"),
        "自定义模板省略 tools section 时不得注入工具章节：{}",
        preview.rendered
    );
    assert!(!preview.rendered.contains("{{"), "{}", preview.rendered);

    let inferred = call_rpc(
        &service,
        &mut state,
        4,
        methods::PROMPT_PREVIEW,
        &PromptPreviewParams {
            template_id: "design".to_owned(),
            workspace: root.join("project").to_string_lossy().into_owned(),
            identity: None,
            mode: None,
        },
    )
    .await;
    assert!(inferred.error.is_none(), "{inferred:?}");
    let inferred: PromptPreviewResult =
        serde_json::from_value(inferred.result.expect("预览结果")).expect("解析预览");
    assert!(
        inferred.rendered.contains("自定义设计身份XYZ"),
        "省略 mode 时应由 design 模板推断模式：{}",
        inferred.rendered
    );

    let invalid_mode = call_rpc(
        &service,
        &mut state,
        5,
        methods::PROMPT_PREVIEW,
        &PromptPreviewParams {
            template_id: "code".to_owned(),
            workspace: "/workspace".to_owned(),
            identity: None,
            mode: Some("unknown".to_owned()),
        },
    )
    .await;
    assert_eq!(
        invalid_mode.error.expect("未知模式应拒绝").code,
        JsonRpcErrorCode::INVALID_PARAMS
    );

    let epoch = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller")
        .controller
        .expect("controller 租约")
        .lease_epoch;
    let turn = call_rpc(
        &service,
        &mut state,
        6,
        methods::TURN_START,
        &TurnStartParams {
            attachments: Vec::new(),
            session_id,
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            prompt: "请生成设计文档".to_owned(),
        },
    )
    .await;
    assert!(turn.error.is_none(), "{turn:?}");
    let _: TurnStartResult =
        serde_json::from_value(turn.result.expect("turn 结果")).expect("解析 turn");
    let request = provider
        .recorded_requests()
        .into_iter()
        .next()
        .expect("模型请求");
    let system = system_text(&request.messages);
    assert!(system.contains("自定义设计身份XYZ"), "{system}");
    assert!(system.contains("用户身份ABC"), "{system}");
    assert!(
        !system.contains("# 可用工具"),
        "会话作用域装配模板同样省略 tools：{system}"
    );
}
