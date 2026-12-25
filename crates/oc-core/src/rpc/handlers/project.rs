//! 项目注册与列表 RPC 处理器。

use oc_protocol::{ProjectAddParams, ProjectListResult, RequestId, RpcResponse};
use serde_json::Value;

use super::super::response::{parse_params, rpc_success, store_error_response};
use super::super::service::CoreService;

impl CoreService {
    pub(in crate::rpc) async fn handle_project_add(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: ProjectAddParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .repositories
            .projects
            .add_project(params.path, params.name)
            .await
        {
            Ok(project) => rpc_success(id, &project),
            Err(error) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_project_list(&self, id: RequestId) -> RpcResponse {
        match self.repositories.projects.list_projects().await {
            Ok(projects) => rpc_success(id, &ProjectListResult { projects }),
            Err(error) => store_error_response(id, error),
        }
    }
}
