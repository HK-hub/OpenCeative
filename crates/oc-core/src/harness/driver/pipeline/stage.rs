//! Turn 阶段枚举与计时器：统一上报阶段耗时与 span 状态。

use std::time::Instant;

use crate::harness::telemetry::{SpanHandle, SpanSpec, SpanStatus};

use super::super::state_machine::StateMachineAgentLoop;

const TURN_STAGE_METRIC: &str = "turn.stage.duration_ms";
const TURN_STAGE_SPAN: &str = "turn.stage";
const ATTR_STAGE: &str = "stage";

/// 单次 turn 的显式执行阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TurnStage {
    /// 会话/设置/模式画像/cwd 解析。
    Prepare,
    /// Hook、检查点、用户消息/Inbox 投递与 TurnStarted 持久化。
    Start,
    /// `AgentRun` 模型/工具循环与收尾。
    Loop,
    /// 成功/取消/失败事件与快照收尾。
    Finish,
}

impl TurnStage {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Prepare => "prepare",
            Self::Start => "start",
            Self::Loop => "loop",
            Self::Finish => "finish",
        }
    }
}

/// 阶段计时器：Drop 不自动上报，调用方必须在成功/失败/取消路径显式 finish。
pub(super) struct StageTimer<'a> {
    agent: &'a StateMachineAgentLoop,
    stage: TurnStage,
    started: Instant,
    span: Box<dyn SpanHandle>,
}

impl<'a> StageTimer<'a> {
    /// 开始阶段计时并创建 `turn.stage` span。
    pub(super) fn start(agent: &'a StateMachineAgentLoop, stage: TurnStage) -> Self {
        let span = agent
            .telemetry
            .span(SpanSpec::new(TURN_STAGE_SPAN).with_attribute(ATTR_STAGE, stage.as_str()));
        Self {
            agent,
            stage,
            started: Instant::now(),
            span,
        }
    }

    /// 以成功状态结束阶段。
    pub(super) fn finish_ok(self) {
        self.finish(SpanStatus::Ok);
    }

    /// 以稳定错误码结束阶段。
    pub(super) fn finish_error(self, failure_code: &str) {
        self.finish(SpanStatus::Error(failure_code.to_owned()));
    }

    fn finish(self, status: SpanStatus) {
        let elapsed_ms = self.started.elapsed().as_secs_f64() * 1_000.0;
        self.agent.telemetry.histogram_ms(
            TURN_STAGE_METRIC,
            elapsed_ms,
            &[(ATTR_STAGE, self.stage.as_str())],
        );
        self.span.finish(status);
    }
}
