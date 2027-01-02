//! 单一基线配置种子：按领域拆分，首次建库时一次写入。

mod checkpoint;
mod config;
mod cron;
mod goal;
mod harness;
mod hooks;
mod inbox;
mod instructions;
mod lease;
mod mcp;
mod memory;
mod outbox;
mod permission;
mod prompt;
mod prompt_input;
mod provider;
mod recovery;
mod shell;
mod side_question;
mod sidecar;
mod skills;
mod subagent;
mod team;
mod telemetry;
mod todo;
mod tools;
mod web_search;
mod worktree;

pub(crate) use config::seed_configs;

use config::SeedConfig;

pub(crate) fn baseline_seeds() -> Vec<SeedConfig> {
    let mut seeds = checkpoint::seeds();
    seeds.extend(inbox::seeds());
    seeds.extend(cron::seeds());
    seeds.extend(harness::seeds());
    seeds.extend(goal::seeds());
    seeds.extend(hooks::seeds());
    seeds.extend(lease::seeds());
    seeds.extend(mcp::seeds());
    seeds.extend(memory::seeds());
    seeds.extend(outbox::seeds());
    seeds.extend(permission::seeds());
    seeds.extend(prompt::seeds());
    seeds.extend(prompt_input::seeds());
    seeds.extend(provider::seeds());
    seeds.extend(recovery::seeds());
    seeds.extend(sidecar::seeds());
    seeds.extend(shell::seeds());
    seeds.extend(side_question::seeds());
    seeds.extend(skills::seeds());
    seeds.extend(subagent::seeds());
    seeds.extend(team::seeds());
    seeds.extend(telemetry::seeds());
    seeds.extend(tools::seeds());
    seeds.extend(web_search::seeds());
    seeds.extend(worktree::seeds());
    seeds.extend(instructions::seeds());
    seeds.extend(todo::seeds());
    seeds
}
