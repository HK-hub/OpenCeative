//! 长期记忆管理 RPC。

use oc_protocol::{
    JsonRpcErrorCode, MemoryDeleteParams, MemoryDeleteResult, MemoryEntryDto, MemoryListParams,
    MemoryListResult, RequestId, RpcResponse,
};
use serde_json::Value;

use crate::harness::memory::{MemoryFilter, MemoryKind, MemoryScope};

use super::super::response::{parse_params, rpc_error, rpc_success};
use super::super::service::CoreService;

const MAX_MEMORY_LIST_LIMIT: u32 = 200;
const INVALID_SCOPE: &str = "scope 只能是 user/project/session 且需配合 scope_id";
const INVALID_KIND: &str = "kind 只能是 preference/fact/decision/procedure";

impl CoreService {
    pub(in crate::rpc) async fn handle_memory_list(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: MemoryListParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let filter = match build_filter(params) {
            Ok(filter) => filter,
            Err(message) => {
                return rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, message);
            }
        };
        match self.repositories.memories.list(filter).await {
            Ok(entries) => rpc_success(
                id,
                &MemoryListResult {
                    entries: entries.into_iter().map(to_dto).collect(),
                },
            ),
            Err(error) => rpc_error(id, JsonRpcErrorCode::INTERNAL_ERROR, error.to_string()),
        }
    }

    pub(in crate::rpc) async fn handle_memory_delete(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: MemoryDeleteParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.repositories.memories.delete(&params.id).await {
            Ok(deleted) => rpc_success(id, &MemoryDeleteResult { deleted }),
            Err(error) => rpc_error(id, JsonRpcErrorCode::INTERNAL_ERROR, error.to_string()),
        }
    }
}

fn build_filter(params: MemoryListParams) -> Result<MemoryFilter, &'static str> {
    let scopes = match (params.scope, params.scope_id) {
        (None, None) => Vec::new(),
        (Some(scope), Some(scope_id)) if !scope_id.trim().is_empty() => {
            let scope = MemoryScope::parse(&scope).ok_or(INVALID_SCOPE)?;
            vec![(scope, scope_id)]
        }
        _ => return Err(INVALID_SCOPE),
    };
    let kinds = match params.kind {
        Some(kind) => vec![MemoryKind::parse(&kind).ok_or(INVALID_KIND)?],
        None => Vec::new(),
    };
    Ok(MemoryFilter {
        scopes,
        kinds,
        limit: params
            .limit
            .map(|limit| usize::try_from(limit.clamp(1, MAX_MEMORY_LIST_LIMIT)).unwrap_or(1)),
    })
}

fn to_dto(entry: crate::harness::memory::MemoryEntry) -> MemoryEntryDto {
    MemoryEntryDto {
        id: entry.id,
        scope: entry.scope.as_str().to_owned(),
        scope_id: entry.scope_id,
        kind: entry.kind.as_str().to_owned(),
        content: entry.content,
        importance: entry.importance,
        pinned: entry.pinned,
        trust: entry.trust.as_str().to_owned(),
        use_count: entry.use_count,
        updated_at_ms: entry.updated_at_ms,
    }
}
