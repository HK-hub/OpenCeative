//! 配置热加载报告、状态与需重启项值对象。

/// 检测到已变更但需重启 Core 才能生效的配置类别。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RestartRequirements {
    /// Provider 协议、base URL、凭据引用或重试/限流/熔断弹性参数变更。
    pub provider: bool,
    /// MCP 服务器列表或 MCP 客户端设置变更。
    pub mcp: bool,
    /// Outbox worker/dispatcher 设置变更。
    pub outbox: bool,
    /// 工具注册开关（subagent/cron/team/worktree/skills enabled）变更。
    pub tool_registration: bool,
    /// 子代理并发信号量容量（`subagent.max_concurrent`）变更。
    pub subagent_concurrency: bool,
    /// OpenTelemetry 遥测导出设置变更。
    pub telemetry: bool,
}

impl RestartRequirements {
    /// 是否存在任一需重启项。
    pub fn any(self) -> bool {
        self.provider
            || self.mcp
            || self.outbox
            || self.tool_registration
            || self.subagent_concurrency
            || self.telemetry
    }
}

/// 一次成功热加载的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsReloadReport {
    /// 发布后的设置代际号。
    pub generation: u64,
    /// 本次发布时刻（UTC Unix 毫秒）。
    pub applied_at_ms: u64,
    /// 本次检测到的需重启项。
    pub restart_required: RestartRequirements,
}

/// 最近一次热加载状态；供诊断与测试查询，不改变对外协议。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsReloadStatus {
    /// 当前生效设置代际号。
    pub generation: u64,
    /// 最近一次成功发布的时刻（UTC Unix 毫秒）。
    pub last_applied_at_ms: Option<u64>,
    /// 最近一次失败的错误摘要；成功后清空。
    pub last_error: Option<String>,
    /// 最近一次成功发布时检测到的需重启项。
    pub restart_required: RestartRequirements,
}
