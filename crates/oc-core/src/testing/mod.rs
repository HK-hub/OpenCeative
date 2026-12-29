//! 白盒单元测试聚合模块：只在不依赖外部进程/网络的场景下访问 crate 内部实现。

mod agent;
mod background;
mod compaction_trigger;
mod context_budget;
mod cron;
mod eval;
mod hooks;
mod mcp;
mod memory;
mod outbox;
mod projection;
mod prompt_cache;
mod prompts;
mod provider_resilience;
mod provider_transport;
mod pty_queries;
mod recovery;
mod sandbox;
mod settings_live;
mod subagent;
mod tasks;
mod team;
mod telemetry_otel;
mod terminal_shell;
mod tool_scheduling;
mod worktree;
