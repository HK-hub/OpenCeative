//! Skill 列表与按需加载 RPC。

use std::path::PathBuf;

use oc_protocol::{
    JsonRpcErrorCode, RequestId, RpcResponse, SkillDescriptor, SkillListParams, SkillListResult,
    SkillLoadParams, SkillLoadResult,
};
use serde_json::Value;

use super::super::response::{parse_params, rpc_error, rpc_success, store_error_response};
use super::super::service::CoreService;
use crate::constants::error_message;
use crate::harness::skills::{SkillError, SkillMetadata};

impl CoreService {
    pub(in crate::rpc) async fn handle_skill_list(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: SkillListParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let project_dir = match self.project_dir(id.clone(), &params.project_id).await {
            Ok(path) => path,
            Err(response) => return *response,
        };
        let catalog = std::sync::Arc::clone(&self.harness.loop_runtime.skills);
        let listed =
            tokio::task::spawn_blocking(move || catalog.list(&PathBuf::from(project_dir))).await;
        match listed {
            Ok(Ok(skills)) => {
                let skills = skills.iter().map(descriptor).collect();
                rpc_success(id, &SkillListResult { skills })
            }
            Ok(Err(error)) => skill_error_response(id, error),
            Err(error) => rpc_error(
                id,
                JsonRpcErrorCode::INTERNAL_ERROR,
                format!("Skill 列表任务失败：{error}"),
            ),
        }
    }

    pub(in crate::rpc) async fn handle_skill_load(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: SkillLoadParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let project_dir = match self.project_dir(id.clone(), &params.project_id).await {
            Ok(path) => path,
            Err(response) => return *response,
        };
        let catalog = std::sync::Arc::clone(&self.harness.loop_runtime.skills);
        let name = params.name;
        let loaded = tokio::task::spawn_blocking(move || {
            let project_dir = PathBuf::from(project_dir);
            let document = catalog.load(&name, &project_dir)?;
            let resources = catalog.resources(&name, &project_dir)?;
            Ok::<_, SkillError>((document, resources))
        })
        .await;
        match loaded {
            Ok(Ok((document, resources))) => rpc_success(
                id,
                &SkillLoadResult {
                    skill: descriptor(&document.metadata),
                    body: document.body,
                    references: resources.references,
                    scripts: resources.scripts,
                },
            ),
            Ok(Err(error)) => skill_error_response(id, error),
            Err(error) => rpc_error(
                id,
                JsonRpcErrorCode::INTERNAL_ERROR,
                format!("Skill 加载任务失败：{error}"),
            ),
        }
    }

    async fn project_dir(
        &self,
        id: RequestId,
        project_id: &str,
    ) -> Result<String, Box<RpcResponse>> {
        match self.repositories.projects.list_projects().await {
            Ok(projects) => projects
                .into_iter()
                .find(|project| project.id == project_id)
                .map(|project| project.path)
                .ok_or_else(|| {
                    Box::new(rpc_error(
                        id,
                        JsonRpcErrorCode::NOT_FOUND,
                        error_message::NOT_FOUND,
                    ))
                }),
            Err(error) => Err(Box::new(store_error_response(id, error))),
        }
    }
}

fn descriptor(metadata: &SkillMetadata) -> SkillDescriptor {
    SkillDescriptor {
        name: metadata.name.clone(),
        description: metadata.description.clone(),
        scope: metadata.scope.as_str().to_owned(),
        allowed_tools: metadata.allowed_tools.clone(),
        metadata: metadata.metadata.clone(),
        license: metadata.license.clone(),
        compatibility: metadata.compatibility.clone(),
        provenance: metadata.dir.to_string_lossy().into_owned(),
    }
}

fn skill_error_response(id: RequestId, error: SkillError) -> RpcResponse {
    match error {
        SkillError::NotFound(_) => rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error.to_string()),
        other => rpc_error(id, JsonRpcErrorCode::INTERNAL_ERROR, other.to_string()),
    }
}
