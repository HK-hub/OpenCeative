//! 系统提示词模板列表与完整分节装配预览 RPC。

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use oc_protocol::{
    JsonRpcErrorCode, PromptListResult, PromptPreviewParams, PromptPreviewResult,
    PromptTemplateDescriptor, RequestId, RpcResponse,
};
use serde_json::Value;

use crate::harness::context::{
    EnvironmentContext, EnvironmentContextProvider, FileProjectInstructionsLoader,
    ProjectInstructions, ProjectInstructionsLoader, SystemEnvironmentContextProvider,
};
use crate::harness::prompts::{
    PromptAssembler, PromptAssemblyInput, PromptIdentityType, PromptVariables,
    TemplatePromptAssembler, apply_environment, builtin_registry, identity_type_for_style,
};
use crate::harness::skills::{SkillIndexSelection, within_token_budget};
use crate::harness::tools::{
    InMemoryToolActivation, RegistryToolCatalog, ToolCatalog, ToolExposurePolicy,
    filter_allowed_entries, select_visible_tools,
};

use super::super::response::{parse_params, rpc_error, rpc_success};
use super::super::service::CoreService;

const ERROR_TEMPLATE_NOT_FOUND: &str = "提示词模板不存在";
const ERROR_EMPTY_WORKSPACE: &str = "workspace 不能为空";
const ERROR_UNKNOWN_MODE: &str = "不支持的模式";
const PREVIEW_SESSION_ID: &str = "prompt-preview";

impl CoreService {
    pub(in crate::rpc) async fn handle_prompt_list(&self, id: RequestId) -> RpcResponse {
        let templates = builtin_registry()
            .list()
            .into_iter()
            .map(|template| PromptTemplateDescriptor {
                id: template.id.clone(),
                name: template.name.clone(),
                description: template.description.clone(),
                category: template.category.as_str().to_owned(),
            })
            .collect();
        rpc_success(id, &PromptListResult { templates })
    }

    pub(in crate::rpc) async fn handle_prompt_preview(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: PromptPreviewParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if params.workspace.trim().is_empty() {
            return rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, ERROR_EMPTY_WORKSPACE);
        }
        if builtin_registry().get(&params.template_id).is_none() {
            return rpc_error(id, JsonRpcErrorCode::NOT_FOUND, ERROR_TEMPLATE_NOT_FOUND);
        }
        let mode = match resolve_preview_mode(params.mode.as_deref(), &params.template_id) {
            Ok(mode) => mode,
            Err(raw) => {
                return rpc_error(
                    id,
                    JsonRpcErrorCode::INVALID_PARAMS,
                    format!("{ERROR_UNKNOWN_MODE}：{raw}"),
                );
            }
        };
        let settings = self.harness.current_settings();
        let workspace = params.workspace;
        let workspace_path = PathBuf::from(&workspace);
        let environment = load_environment(
            Arc::clone(&settings),
            workspace_path.clone(),
            workspace.clone(),
        )
        .await;
        let skill_index = self.preview_skills(&settings, workspace_path.clone()).await;
        let instructions = load_instructions(workspace_path)
            .await
            .unwrap_or_else(ProjectInstructions::default);
        let (tools, deferred_tool_count) = self.preview_tools(mode, &settings);
        let mut input = PromptAssemblyInput {
            session_id: PREVIEW_SESSION_ID.to_owned(),
            mode: mode.to_owned(),
            identity: settings.prompts.identity(mode).to_owned(),
            style_template: params.template_id,
            assembly_template: settings.prompts.assembly_template(mode).to_owned(),
            user_identity: params
                .identity
                .unwrap_or_else(|| settings.identity_prompt.clone()),
            workspace,
            additional_dirs: Vec::new(),
            platform: String::new(),
            shell: String::new(),
            date: String::new(),
            git_branch: None,
            git_dirty: None,
            tools,
            deferred_tool_count,
            skills: skill_index.skills,
            omitted_skills: skill_index.omitted,
            project_instructions: Some(instructions),
        };
        apply_environment(&mut input, &environment);
        let rendered = TemplatePromptAssembler::new()
            .assemble(&input)
            .system_prompt;
        rpc_success(id, &PromptPreviewResult { rendered })
    }

    fn preview_tools(
        &self,
        mode: &str,
        settings: &crate::harness::settings::HarnessSettings,
    ) -> (Vec<crate::harness::provider::ToolDefinition>, usize) {
        let catalog = RegistryToolCatalog::new(Arc::clone(&self.harness.tools));
        let allowed: Option<BTreeSet<String>> = self
            .harness
            .modes
            .get(mode)
            .and_then(|capability| capability.allowed_tools.clone())
            .map(|names| names.into_iter().collect());
        let mut entries = filter_allowed_entries(catalog.entries(), allowed.as_ref());
        if !settings.question.enabled {
            entries.retain(|entry| entry.definition.name != oc_protocol::tools::ASK_USER_QUESTION);
        }
        let Ok(policy) = ToolExposurePolicy::from_settings(&settings.tool_search) else {
            return (
                entries.into_iter().map(|entry| entry.definition).collect(),
                0,
            );
        };
        select_visible_tools(entries, &policy, &InMemoryToolActivation::new())
    }

    async fn preview_skills(
        &self,
        settings: &Arc<crate::harness::settings::HarnessSettings>,
        workspace: PathBuf,
    ) -> SkillIndexSelection {
        if !settings.skills.enabled {
            return SkillIndexSelection::default();
        }
        let catalog = Arc::clone(&self.harness.loop_runtime.skills);
        let listed = tokio::task::spawn_blocking(move || catalog.list(&workspace)).await;
        let Ok(Ok(skills)) = listed else {
            return SkillIndexSelection::default();
        };
        let estimator = Arc::clone(&self.harness.estimator);
        within_token_budget(skills, settings.skills.max_tokens, |text| {
            estimator.estimate_text(text)
        })
    }
}

fn resolve_preview_mode(mode: Option<&str>, template_id: &str) -> Result<&'static str, String> {
    match mode.map(str::trim).filter(|value| !value.is_empty()) {
        Some(raw) => PromptIdentityType::parse(raw)
            .map(PromptIdentityType::id)
            .ok_or_else(|| raw.to_owned()),
        None => Ok(identity_type_for_style(template_id).id()),
    }
}

async fn load_environment(
    settings: Arc<crate::harness::settings::HarnessSettings>,
    workspace_path: PathBuf,
    workspace: String,
) -> EnvironmentContext {
    let fallback = EnvironmentContext {
        workspace,
        platform: PromptVariables::detect_platform().to_owned(),
        shell: settings
            .command_shell_path
            .clone()
            .unwrap_or_else(|| settings.command_shell.as_str().to_owned()),
        date_utc: PromptVariables::today_utc(),
        git_branch: None,
        git_dirty: None,
    };
    let snapshot = tokio::task::spawn_blocking(move || {
        SystemEnvironmentContextProvider::new().snapshot(&workspace_path, &settings)
    })
    .await;
    match snapshot {
        Ok(environment) => environment,
        Err(_) => fallback,
    }
}

async fn load_instructions(workspace: PathBuf) -> Option<ProjectInstructions> {
    let loader = FileProjectInstructionsLoader::new();
    tokio::task::spawn_blocking(move || loader.load(&workspace))
        .await
        .ok()
}
