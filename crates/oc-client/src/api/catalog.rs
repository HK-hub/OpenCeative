//! 模型、模式、Agent Profile、技能、配置中心与账单的类型化方法。

use oc_protocol::{
    AgentListResult, AgentProfileDescriptor, ConfigDefinitionDto, ConfigGetParams,
    ConfigListParams, ConfigListResult, ConfigResolvedDto, ConfigSetParams, ConfigValueDto,
    ModeCapabilityPack, ModeListResult, ModelDescriptorDto, ModelListParams, ModelListResult,
    RuntimeCostParams, RuntimeCostResult, SkillDescriptor, SkillListParams, SkillListResult,
    methods,
};
use serde_json::Value;

use crate::client::CoreClient;
use crate::error::ClientError;

const CONFIG_ACTOR: &str = "opencreative-tui";
const CONFIG_SCOPE_SESSION: &str = "session";

impl CoreClient {
    /// 列出可用模型目录（可选触发远端刷新）。
    pub async fn list_models(&self, refresh: bool) -> Result<Vec<ModelDescriptorDto>, ClientError> {
        let result: ModelListResult = self
            .call(methods::MODEL_LIST, &ModelListParams { refresh })
            .await?;
        Ok(result.models)
    }

    /// 列出可用工作模式能力包。
    pub async fn list_modes(&self) -> Result<Vec<ModeCapabilityPack>, ClientError> {
        let result: ModeListResult = self.call(methods::MODE_LIST, &()).await?;
        Ok(result.modes)
    }

    /// 列出可用 Agent Profile。
    pub async fn list_agents(&self) -> Result<Vec<AgentProfileDescriptor>, ClientError> {
        let result: AgentListResult = self.call(methods::AGENT_LIST, &()).await?;
        Ok(result.agents)
    }

    /// 列出项目可见技能。
    pub async fn list_skills(&self, project_id: &str) -> Result<Vec<SkillDescriptor>, ClientError> {
        let result: SkillListResult = self
            .call(
                methods::SKILL_LIST,
                &SkillListParams {
                    project_id: project_id.to_owned(),
                },
            )
            .await?;
        Ok(result.skills)
    }

    /// 列出配置中心定义（可按分类过滤）。
    pub async fn list_config(
        &self,
        category: Option<&str>,
    ) -> Result<Vec<ConfigDefinitionDto>, ClientError> {
        let result: ConfigListResult = self
            .call(
                methods::CONFIG_LIST,
                &ConfigListParams {
                    category: category.map(str::to_owned),
                    tag: None,
                },
            )
            .await?;
        Ok(result.definitions)
    }

    /// 解析指定配置键在会话上下文中的有效值。
    pub async fn get_config(
        &self,
        key: &str,
        session_id: Option<&str>,
    ) -> Result<ConfigResolvedDto, ClientError> {
        self.call(
            methods::CONFIG_GET,
            &ConfigGetParams {
                config_key: key.to_owned(),
                project_id: None,
                mode: None,
                agent_profile: None,
                session_id: session_id.map(str::to_owned),
            },
        )
        .await
    }

    /// 写入会话作用域配置（例如模型切换 `harness.default_model`、权限模式 `permission.mode`）。
    pub async fn set_session_config(
        &self,
        session_id: &str,
        key: &str,
        value: Value,
    ) -> Result<ConfigValueDto, ClientError> {
        self.call(
            methods::CONFIG_SET,
            &ConfigSetParams {
                config_key: key.to_owned(),
                scope_type: CONFIG_SCOPE_SESSION.to_owned(),
                scope_id: session_id.to_owned(),
                value,
                expected_version: None,
                actor: CONFIG_ACTOR.to_owned(),
                reason: Some("opencreative-tui 会话设置".to_owned()),
            },
        )
        .await
    }

    /// 查询持久化模型调用账单汇总（可按会话过滤）。
    pub async fn runtime_cost(
        &self,
        session_id: Option<&str>,
    ) -> Result<RuntimeCostResult, ClientError> {
        self.call(
            methods::RUNTIME_COST,
            &RuntimeCostParams {
                project_id: None,
                session_id: session_id.map(str::to_owned),
                model: None,
                from_ms: None,
                to_ms: None,
            },
        )
        .await
    }
}
