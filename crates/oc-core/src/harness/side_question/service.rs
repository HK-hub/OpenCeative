//! 默认侧问服务：复用上下文投影与 Provider，一次完成且不写会话消息/事件。

use std::sync::Arc;
use std::time::Instant;

use tokio::sync::watch;

use crate::domain::models::ModelCallKind;
use crate::domain::repositories::Repositories;
use crate::harness::clock::{Clock, IdGenerator};
use crate::harness::context::{
    ContextAssembler, ContextRequest, PromptCacheRequest, PromptCacheStrategy, prune_tool_results,
};
use crate::harness::provider::{
    ChatMessage, ChatProvider, ChatRequest, CostRecordRequest, CostRecorder,
};
use crate::harness::session_scope::SessionSettingsResolver;
use crate::harness::settings::SettingsProvider;

use super::ports::{
    SideQuestionError, SideQuestionFuture, SideQuestionRequest, SideQuestionResult,
    SideQuestionService,
};

const SIDE_QUESTION_INSTRUCTIONS: &str = "\n\n# 侧问模式\n用户正在询问关于当前会话的快速侧问。仅根据已有对话直接、简洁地回答；不要调用工具，不要执行动作，不要声称执行了未发生的操作。";

/// 侧问服务依赖。
pub struct SideQuestionDeps {
    /// 仓储集合。
    pub repositories: Repositories,
    /// 模型 Provider。
    pub provider: Arc<dyn ChatProvider>,
    /// 上下文组装器。
    pub context: Arc<dyn ContextAssembler>,
    /// 会话作用域解析器。
    pub scope_resolver: Arc<dyn SessionSettingsResolver>,
    /// 基础设置提供者。
    pub settings: Arc<dyn SettingsProvider>,
    /// Prompt Cache 策略。
    pub prompt_cache: Arc<dyn PromptCacheStrategy>,
    /// 成本记账器。
    pub cost_recorder: Arc<CostRecorder>,
    /// 时钟。
    pub clock: Arc<dyn Clock>,
    /// 标识生成器。
    pub ids: Arc<dyn IdGenerator>,
}

/// 默认侧问服务。
pub struct DefaultSideQuestionService {
    deps: SideQuestionDeps,
}

impl DefaultSideQuestionService {
    /// 使用依赖集合创建服务。
    pub fn new(deps: SideQuestionDeps) -> Self {
        Self { deps }
    }
}

impl SideQuestionService for DefaultSideQuestionService {
    fn ask<'a>(
        &'a self,
        request: SideQuestionRequest,
    ) -> SideQuestionFuture<'a, Result<SideQuestionResult, SideQuestionError>> {
        Box::pin(async move { self.ask_inner(request).await })
    }
}

impl DefaultSideQuestionService {
    async fn ask_inner(
        &self,
        request: SideQuestionRequest,
    ) -> Result<SideQuestionResult, SideQuestionError> {
        let session = self
            .deps
            .repositories
            .sessions
            .get_session(&request.session_id)
            .await?
            .ok_or(SideQuestionError::SessionNotFound)?;
        let resolved = self
            .deps
            .scope_resolver
            .resolve(&session, self.deps.settings.snapshot())
            .await?;
        let settings = resolved.settings;
        settings.side_question.validate()?;
        if !settings.side_question.enabled {
            return Err(SideQuestionError::Disabled);
        }
        let question = request.question.trim().to_owned();
        if question.is_empty() {
            return Err(SideQuestionError::InvalidQuestion(
                "问题不能为空".to_owned(),
            ));
        }
        if question.chars().count() > settings.side_question.max_question_chars {
            return Err(SideQuestionError::InvalidQuestion(format!(
                "问题不能超过 {} 个字符",
                settings.side_question.max_question_chars
            )));
        }
        let mut messages = self
            .deps
            .repositories
            .messages
            .list_messages(&session.id)
            .await?;
        prune_tool_results(
            &mut messages,
            settings.tool_result_keep_recent,
            settings.tool_result_prune_chars,
        );
        let active_head = messages.last().map(|message| message.id.clone());
        let compaction = match active_head.as_deref() {
            Some(head) => {
                self.deps
                    .repositories
                    .compactions
                    .latest_for_head(&session.id, Some(head))
                    .await?
            }
            None => None,
        };
        let system_prompt = format!(
            "{}{SIDE_QUESTION_INSTRUCTIONS}",
            settings.render_system_prompt_for_mode(&session.mode, &session.cwd)
        );
        let tools = Vec::new();
        let projection = self.deps.context.assemble(&ContextRequest {
            system_prompt: &system_prompt,
            messages: &messages,
            compaction: compaction.as_ref(),
            tools: &tools,
            memory: &[],
            skills: &[],
            omitted_skills: 0,
            project_instructions: None,
            environment: None,
            todos: &[],
            goal: None,
        });
        let mut chat_messages = projection.messages;
        chat_messages.push(ChatMessage::user(question));
        let model = settings.default_model.clone();
        let prompt_cache = settings.prompt_cache_enabled.then(|| {
            self.deps.prompt_cache.plan(&PromptCacheRequest {
                model: &model,
                system_prompt: &system_prompt,
                tools: &tools,
                supports_prompt_cache: self
                    .deps
                    .provider
                    .capabilities(&model)
                    .supports_prompt_cache,
            })
        });
        let chat_request = ChatRequest {
            model: model.clone(),
            messages: chat_messages,
            tools,
            structured_output: None,
            prompt_cache: prompt_cache.flatten(),
            max_output_tokens: Some(settings.side_question.max_output_tokens),
            reasoning_effort: settings.reasoning_effort.clone(),
        };
        let (_cancel_tx, cancel_rx) = watch::channel(false);
        let started = Instant::now();
        let response = self.deps.provider.complete(chat_request, cancel_rx).await?;
        let answer = response.content.unwrap_or_default().trim().to_owned();
        if answer.is_empty() {
            return Err(SideQuestionError::EmptyAnswer);
        }
        let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.deps
            .cost_recorder
            .record(CostRecordRequest {
                id: self.deps.ids.new_id(),
                project_id: session.project_id,
                session_id: session.id,
                run_id: None,
                turn_id: None,
                kind: ModelCallKind::SideQuestion,
                model,
                usage: response.usage,
                latency_ms,
                created_at_ms: self.deps.clock.now_ms(),
            })
            .await?;
        Ok(SideQuestionResult { answer })
    }
}
