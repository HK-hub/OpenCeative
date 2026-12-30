//! AskUserQuestion RPC 与实时等待集成测试：turn 阻塞、controller 校验、非法答案与默认不超时。

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::harness_support::{final_response, tool_response};
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::harness::MockProvider;
use oc_core::harness::clock::{ManualClock, UuidIdGenerator};
use oc_core::harness::question::{QuestionBroker, QuestionGateway, QuestionRequest};
use oc_protocol::{
    AskQuestionAnswer, AskQuestionItem, AskQuestionOption, JsonRpcErrorCode, QuestionListParams,
    QuestionListResult, QuestionRespondParams, QuestionRespondResult, QuestionSelectionMode,
    RequestId, RpcRequest, RpcResponse, TurnStartParams, TurnStartResult, methods, tools,
};
use serde_json::json;

fn ask_tool_arguments() -> String {
    json!({
        "questions": [{
            "id": "framework",
            "title": "桌面端框架选择",
            "description": "测试",
            "selection_mode": "single",
            "option_items": [
                {"id": "tauri", "title": "Tauri", "content": "体积小", "recommended": true},
                {"id": "electron", "title": "Electron", "content": "生态成熟", "recommended": false}
            ]
        }]
    })
    .to_string()
}

async fn call_rpc(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    method: &str,
    params: serde_json::Value,
) -> RpcResponse {
    service
        .handle(
            state,
            RpcRequest::from_params(RequestId::Integer(id), method, &params).expect("构造 RPC"),
        )
        .await
}

#[tokio::test]
async fn turn_waits_for_question_rpc_and_returns_answer_to_model() {
    let root = temp_root("oc-question-rpc");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call-question",
            tools::ASK_USER_QUESTION,
            &ask_tool_arguments(),
        ),
        final_response("已完成选择"),
    ]));
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        provider.clone(),
    )
    .expect("CoreService");
    let epoch = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller")
        .controller
        .expect("controller 租约")
        .lease_epoch;
    let turn_service = service.clone();
    let turn_session = session_id.clone();
    let turn_task = tokio::spawn(async move {
        let mut state = initialized_state(&turn_service).await;
        turn_service
            .handle(
                &mut state,
                RpcRequest::from_params(
                    RequestId::Integer(10),
                    methods::TURN_START,
                    &TurnStartParams {
                        attachments: Vec::new(),
                        session_id: turn_session,
                        client_id: "client-a".to_owned(),
                        lease_epoch: epoch,
                        prompt: "请询问我技术选型".to_owned(),
                    },
                )
                .expect("turn.start"),
            )
            .await
    });

    let mut state = initialized_state(&service).await;
    let pending = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let response = call_rpc(
                &service,
                &mut state,
                11,
                methods::QUESTION_LIST,
                serde_json::to_value(QuestionListParams {
                    session_id: session_id.clone(),
                })
                .expect("序列化参数"),
            )
            .await;
            let result: QuestionListResult =
                serde_json::from_value(response.result.expect("列表结果")).expect("解析列表");
            if !result.questions.is_empty() {
                break result.questions[0].id.clone();
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("等待待回答问题");

    let stale = call_rpc(
        &service,
        &mut state,
        12,
        methods::QUESTION_RESPOND,
        serde_json::to_value(QuestionRespondParams {
            session_id: session_id.clone(),
            question_id: pending.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch + 99,
            answers: Vec::new(),
            supplement: None,
        })
        .expect("序列化参数"),
    )
    .await;
    assert_eq!(
        stale.error.expect("过期 epoch 应拒绝").code,
        JsonRpcErrorCode::UNAUTHORIZED
    );

    let invalid = call_rpc(
        &service,
        &mut state,
        13,
        methods::QUESTION_RESPOND,
        serde_json::to_value(QuestionRespondParams {
            session_id: session_id.clone(),
            question_id: pending.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            answers: Vec::new(),
            supplement: None,
        })
        .expect("序列化参数"),
    )
    .await;
    assert_eq!(
        invalid.error.expect("非法答案应拒绝").code,
        JsonRpcErrorCode::INVALID_PARAMS
    );

    let responded = call_rpc(
        &service,
        &mut state,
        14,
        methods::QUESTION_RESPOND,
        serde_json::to_value(QuestionRespondParams {
            session_id: session_id.clone(),
            question_id: pending,
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            answers: vec![AskQuestionAnswer {
                question_id: "framework".to_owned(),
                selected_option_ids: vec!["tauri".to_owned()],
                custom_answer: None,
            }],
            supplement: Some("请继续保持中文".to_owned()),
        })
        .expect("序列化参数"),
    )
    .await;
    assert!(responded.error.is_none(), "{responded:?}");
    let responded: QuestionRespondResult =
        serde_json::from_value(responded.result.expect("回答结果")).expect("解析回答结果");
    assert!(responded.resolved);

    let turn_response = turn_task.await.expect("turn 任务可 join");
    assert!(turn_response.error.is_none(), "{turn_response:?}");
    let turn: TurnStartResult =
        serde_json::from_value(turn_response.result.expect("turn 结果")).expect("解析 turn 结果");
    assert_eq!(turn.final_response, "已完成选择");

    let requests = provider.recorded_requests();
    assert_eq!(
        requests.len(),
        2,
        "第一次模型调用后等待回答，再调用一次模型"
    );
    let tool_result = requests[1]
        .messages
        .iter()
        .find(|message| message.role == oc_core::harness::ChatRole::Tool)
        .and_then(|message| message.text())
        .expect("第二轮请求包含工具结果");
    assert!(
        tool_result.contains("\"selected_option_ids\""),
        "{tool_result}"
    );
    assert!(tool_result.contains("tauri"), "{tool_result}");
    assert!(tool_result.contains("请继续保持中文"), "{tool_result}");
}

fn single_question() -> Vec<AskQuestionItem> {
    vec![AskQuestionItem {
        id: "framework".to_owned(),
        title: "桌面端框架选择".to_owned(),
        description: String::new(),
        selection_mode: QuestionSelectionMode::Single,
        option_items: vec![AskQuestionOption {
            id: "tauri".to_owned(),
            title: "Tauri".to_owned(),
            content: String::new(),
            recommended: true,
        }],
    }]
}

#[tokio::test]
async fn no_timeout_question_waits_until_user_answers() {
    let root = temp_root("oc-question-no-timeout");
    let (repositories, session_id) = setup_session(&root).await;
    let broker = Arc::new(QuestionBroker::new(
        &repositories,
        Arc::new(ManualClock::new(1_000)),
        Arc::new(UuidIdGenerator),
    ));
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let mut waiter = {
        let broker = Arc::clone(&broker);
        let request = QuestionRequest {
            session_id: session_id.clone(),
            run_id: "run-1".to_owned(),
            turn_id: "turn-1".to_owned(),
            tool_call_id: "call-1".to_owned(),
            controller_epoch: None,
            timeout_ms: None,
            questions: single_question(),
        };
        tokio::spawn(async move { broker.ask(request, cancel_rx).await })
    };
    tokio::time::timeout(Duration::from_secs(5), async {
        while broker.pending_count() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("等待待回答问题");
    assert!(
        tokio::time::timeout(Duration::from_millis(30), &mut waiter)
            .await
            .is_err(),
        "默认不超时的问题不得自动结束"
    );
    let listed = broker.list(&session_id).await.expect("列出待回答问题");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].expires_at_ms, None);
    let outcome = broker
        .resolve(
            &session_id,
            &listed[0].id,
            1,
            &[AskQuestionAnswer {
                question_id: "framework".to_owned(),
                selected_option_ids: vec!["tauri".to_owned()],
                custom_answer: None,
            }],
            None,
        )
        .await
        .expect("提交答案");
    assert!(outcome.is_resolved());
    let result = waiter.await.expect("join").expect("回答成功");
    assert_eq!(result.answers.len(), 1);
}
