//! Turn 生命周期公共入口：普通、附件、cwd 覆盖、注入、预分配标识与 Inbox 批次 turn。

use std::path::PathBuf;

use oc_protocol::{MessageAttachment, TurnStartResult};
use tokio::sync::watch;

use crate::harness::error::HarnessError;

use super::super::state_machine::StateMachineAgentLoop;
use super::super::types::TurnIdentifiers;
use super::request::TurnInvocation;

impl StateMachineAgentLoop {
    /// 执行一轮对话：用户输入 → 模型 → 工具/审批 → 模型 → 最终答复。
    pub async fn run_turn(
        &self,
        session_id: &str,
        prompt: String,
        cancel: watch::Receiver<bool>,
    ) -> Result<TurnStartResult, HarnessError> {
        self.run_turn_internal(
            session_id,
            TurnInvocation {
                prompt: Some(prompt),
                attachments: Vec::new(),
                cwd_override: None,
                identifiers: None,
                from_inbox: false,
                model_policy: None,
                resolve_input: true,
            },
            cancel,
        )
        .await
    }

    /// 执行一轮带多模态附件的对话。
    pub async fn run_turn_with_attachments(
        &self,
        session_id: &str,
        prompt: String,
        attachments: Vec<MessageAttachment>,
        cancel: watch::Receiver<bool>,
    ) -> Result<TurnStartResult, HarnessError> {
        self.run_turn_internal(
            session_id,
            TurnInvocation {
                prompt: Some(prompt),
                attachments,
                cwd_override: None,
                identifiers: None,
                from_inbox: false,
                model_policy: None,
                resolve_input: true,
            },
            cancel,
        )
        .await
    }

    /// 执行一轮带 cwd 覆盖的对话（例如任务绑定的 worktree）。
    pub async fn run_turn_with_cwd(
        &self,
        session_id: &str,
        prompt: String,
        cwd_override: Option<PathBuf>,
        cancel: watch::Receiver<bool>,
    ) -> Result<TurnStartResult, HarnessError> {
        self.run_turn_internal(
            session_id,
            TurnInvocation {
                prompt: Some(prompt),
                attachments: Vec::new(),
                cwd_override,
                identifiers: None,
                from_inbox: false,
                model_policy: None,
                resolve_input: true,
            },
            cancel,
        )
        .await
    }

    /// 执行一轮已由调用方注入输入消息的 turn（后台子代理完成通知等场景）。
    ///
    /// 不追加新的用户消息：调用方必须先向该会话写入通知消息；其余流程与
    /// [`Self::run_turn`] 一致，调用方需通过 `TurnRegistry` 取得单活 turn 守卫。
    pub async fn run_injected_turn(
        &self,
        session_id: &str,
        cancel: watch::Receiver<bool>,
    ) -> Result<TurnStartResult, HarnessError> {
        self.run_turn_internal(
            session_id,
            TurnInvocation {
                prompt: None,
                attachments: Vec::new(),
                cwd_override: None,
                identifiers: None,
                from_inbox: false,
                model_policy: None,
                resolve_input: false,
            },
            cancel,
        )
        .await
    }

    /// 使用调用方预分配的 run/turn 标识执行一轮对话（异步提交使用）。
    pub async fn run_turn_with_ids(
        &self,
        session_id: &str,
        prompt: String,
        cancel: watch::Receiver<bool>,
        identifiers: TurnIdentifiers,
    ) -> Result<TurnStartResult, HarnessError> {
        self.run_turn_internal(
            session_id,
            TurnInvocation {
                prompt: Some(prompt),
                attachments: Vec::new(),
                cwd_override: None,
                identifiers: Some(identifiers),
                from_inbox: false,
                model_policy: None,
                resolve_input: true,
            },
            cancel,
        )
        .await
    }

    /// 使用调用方预分配标识执行带附件的异步 turn。
    pub async fn run_turn_with_ids_and_attachments(
        &self,
        session_id: &str,
        prompt: String,
        attachments: Vec<MessageAttachment>,
        cancel: watch::Receiver<bool>,
        identifiers: TurnIdentifiers,
    ) -> Result<TurnStartResult, HarnessError> {
        self.run_turn_internal(
            session_id,
            TurnInvocation {
                prompt: Some(prompt),
                attachments,
                cwd_override: None,
                identifiers: Some(identifiers),
                from_inbox: false,
                model_policy: None,
                resolve_input: true,
            },
            cancel,
        )
        .await
    }

    /// 由 Inbox 调度器启动一轮：开始事务内重新选择批次并原子投递。
    pub async fn run_inbox_turn(
        &self,
        session_id: &str,
        cancel: watch::Receiver<bool>,
    ) -> Result<TurnStartResult, HarnessError> {
        self.run_turn_internal(
            session_id,
            TurnInvocation {
                prompt: None,
                attachments: Vec::new(),
                cwd_override: None,
                identifiers: None,
                from_inbox: true,
                model_policy: None,
                resolve_input: true,
            },
            cancel,
        )
        .await
    }

    pub(in crate::harness::driver) async fn run_loop_request(
        &self,
        request: super::super::types::LoopRequest,
        cancel: watch::Receiver<bool>,
    ) -> Result<TurnStartResult, HarnessError> {
        self.run_turn_internal(
            &request.session_id,
            TurnInvocation {
                prompt: Some(request.prompt),
                attachments: Vec::new(),
                cwd_override: request.cwd_override,
                identifiers: None,
                from_inbox: false,
                model_policy: request.model_policy,
                resolve_input: true,
            },
            cancel,
        )
        .await
    }
}
