//! 系统提示词模板列表与预览 RPC。

use oc_protocol::{
    JsonRpcErrorCode, PromptListResult, PromptPreviewParams, PromptPreviewResult,
    PromptTemplateDescriptor, RequestId, RpcResponse,
};
use serde_json::Value;

use crate::harness::prompts::{PromptVariables, builtin_registry, compose};

use super::super::response::{parse_params, rpc_error, rpc_success};
use super::super::service::CoreService;

const ERROR_TEMPLATE_NOT_FOUND: &str = "提示词模板不存在";
const ERROR_EMPTY_WORKSPACE: &str = "workspace 不能为空";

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
        let Some(template) = builtin_registry().get(&params.template_id) else {
            return rpc_error(id, JsonRpcErrorCode::NOT_FOUND, ERROR_TEMPLATE_NOT_FOUND);
        };
        let variables = PromptVariables {
            workspace: params.workspace,
            platform: PromptVariables::detect_platform().to_owned(),
            identity: params.identity.unwrap_or_default(),
            date: PromptVariables::today_utc(),
        };
        rpc_success(
            id,
            &PromptPreviewResult {
                rendered: compose(template, &variables),
            },
        )
    }
}
