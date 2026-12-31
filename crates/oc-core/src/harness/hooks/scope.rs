//! Hook 作用域：会话、run、turn、工作目录与当前模型/Provider 上下文。

use std::path::Path;

use oc_protocol::Session;

use crate::harness::provider::ChatProvider;

/// 一次 Hook 事件的身份与运行环境作用域。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HookScope {
    session_id: String,
    run_id: String,
    turn_id: String,
    cwd: String,
    model: Option<String>,
    provider: Option<String>,
    protocol: Option<String>,
    mode: Option<String>,
    agent_profile: Option<String>,
}

impl HookScope {
    /// 创建 Hook 作用域（会话、run、turn 与工作目录）。
    pub fn new(
        session_id: impl Into<String>,
        run_id: impl Into<String>,
        turn_id: impl Into<String>,
        cwd: impl Into<String>,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            run_id: run_id.into(),
            turn_id: turn_id.into(),
            cwd: cwd.into(),
            model: None,
            provider: None,
            protocol: None,
            mode: None,
            agent_profile: None,
        }
    }

    /// 使用 `Path` 作为工作目录创建作用域。
    pub fn with_cwd(
        session_id: impl Into<String>,
        run_id: impl Into<String>,
        turn_id: impl Into<String>,
        cwd: &std::path::Path,
    ) -> Self {
        Self::new(
            session_id,
            run_id,
            turn_id,
            cwd.to_string_lossy().into_owned(),
        )
    }

    /// 基于会话、Provider 身份与 turn 上下文构造完整 Hook 作用域。
    ///
    /// 字段填充顺序：session/run/turn/cwd → mode → agent_profile → model →
    /// provider → protocol；空字符串不写入，避免 matcher 被伪值命中。
    /// 所有会话级 Hook 分发点必须使用本方法，禁止各自拼装缺失字段的 scope。
    pub fn for_session(
        session: &Session,
        provider: &dyn ChatProvider,
        run_id: impl Into<String>,
        turn_id: impl Into<String>,
        cwd: &Path,
        model: Option<&str>,
    ) -> Self {
        let mut scope =
            Self::with_cwd(&session.id, run_id, turn_id, cwd).with_mode(session.mode.clone());
        if let Some(profile) = session
            .agent_profile
            .as_deref()
            .filter(|profile| !profile.is_empty())
        {
            scope = scope.with_agent_profile(profile);
        }
        if let Some(model) = model.filter(|model| !model.is_empty()) {
            scope = scope.with_model(model);
        }
        let provider_name = provider.provider_name();
        if !provider_name.is_empty() {
            scope = scope.with_provider(provider_name);
        }
        if let Some(protocol) = provider.protocol() {
            scope = scope.with_protocol(protocol.as_str());
        }
        scope
    }

    /// 注入当前生效模型标识。
    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    /// 注入当前 Provider 标识。
    pub fn with_provider(mut self, provider: impl Into<String>) -> Self {
        self.provider = Some(provider.into());
        self
    }

    /// 注入当前 Provider 协议标识。
    pub fn with_protocol(mut self, protocol: impl Into<String>) -> Self {
        self.protocol = Some(protocol.into());
        self
    }

    /// 注入当前工作模式。
    pub fn with_mode(mut self, mode: impl Into<String>) -> Self {
        self.mode = Some(mode.into());
        self
    }

    /// 注入当前 Agent Profile。
    pub fn with_agent_profile(mut self, profile: impl Into<String>) -> Self {
        self.agent_profile = Some(profile.into());
        self
    }

    /// 所属会话标识。
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// 所属 run 标识。
    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    /// 所属 turn 标识。
    pub fn turn_id(&self) -> &str {
        &self.turn_id
    }

    /// 本轮生效的工作目录。
    pub fn cwd(&self) -> &str {
        &self.cwd
    }

    /// 当前生效模型。
    pub fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }

    /// 当前 Provider 标识。
    pub fn provider(&self) -> Option<&str> {
        self.provider.as_deref()
    }

    /// 当前 Provider 协议。
    pub fn protocol(&self) -> Option<&str> {
        self.protocol.as_deref()
    }

    /// 当前工作模式。
    pub fn mode(&self) -> Option<&str> {
        self.mode.as_deref()
    }

    /// 当前 Agent Profile。
    pub fn agent_profile(&self) -> Option<&str> {
        self.agent_profile.as_deref()
    }
}
