# 调研与决策：Harness 全量模块目录化与规范固化

- 日期：2026-12-25
- 关联规范：根目录 `AGENTS.md`、`.claude/rules/00-structure.md`、`docs/rules/README.md` 第 16/18/19/21 条、`docs/standards/rust.md`、`docs/standards/sqlite.md`
- 参考项目：`references/codex`、`references/claude-code`、`references/opencode`、`references/pi`（只读，不复制源码）
- 结论：在不改变公共协议、数据库迁移语义与运行时行为的前提下，将剩余大文件全部按组件/聚合/版本/职责拆为目录模块，并把粒度、注释、常量、测试聚合规则直接写入 `AGENTS.md`、`.claude/rules/`、`docs/rules/` 与 `docs/standards/`。

## 1. 用户决策与无选项工具处理

用户要求“不仅仅是重构 tools 模块，而是之前的所有模块、所有 Harness 工程组件、方案、结构、算法；重构前先把规范写到 `AGENTS.md`、rules 等里，特别是 Codex 的规则位置和 Claude Code 的”。

当前运行模式不提供 `request_user_input` 选项工具，因此按仓库规则采用推荐方案并在此记录理由与边界，不再逐项弹窗阻塞实施。

## 2. 参考项目规则布局证据

| 参考项目 | 规则位置与做法 | 吸收结论 |
|---|---|---|
| Codex | 根目录与嵌套 `AGENTS.md`（如 `codex-rs/code-mode-host/AGENTS.md`、`exec-sandbox/src/sandbox_integrity/AGENTS.md`、`tui/src/bottom_pane/AGENTS.md`）就近约束子目录 | 根 `AGENTS.md` 保存全局强制规则，`crates/oc-core/AGENTS.md` 与 `harness/AGENTS.md` 保存目录级补充规则 |
| Claude Code | 根 `CLAUDE.md` 通过 `@AGENTS.md` 加载，`.claude/rules/` 保存自动加载的精简硬约束 | 新增 `CLAUDE.md` 与 `.claude/rules/{00-structure,01-quality,02-workflow}.md`，内容与 `AGENTS.md` 同步 |
| OpenCode / Pi | 单文件职责过大时会导致工具、状态机、协议解析耦合，难以替换 port 与独立测试 | 单一职责目录化，`mod.rs` 只做模块说明/声明/re-export；测试从生产文件迁出 |

## 3. 目录拆分决策

| 范围 | 拆分前 | 拆分后 |
|---|---|---|
| Policy | `harness/policy.rs` | `policy/{mod,types,ports,scope,subject,rules,pipeline,engine,risk}.rs` + `guardrails/{mod,path_escape,dangerous_command}.rs` |
| Approval | `harness/approval.rs` | `approval/{mod,types,ports,auto,broker}.rs` |
| Context | `harness/context.rs` | `context/{mod,types,ports,estimator,index,assembler}.rs` + `fragments/{mod,system_prompt,compaction_summary,conversation}.rs` |
| Tool Executor | `harness/tool_executor.rs` | `tool_executor/{mod,types,ports,deps,constants,digest,events,result_policy,prepare,approve,execute,executor}.rs` |
| Driver | `harness/driver.rs` | `driver/{mod,types,ports,error,turn_registry,recovery,assembly,support,state_machine,turn_lifecycle,loop_runner,model_step,tool_step}.rs` |
| Provider / MCP / Search / Execution / Compaction / Tools | 单文件或多组件混放 | 组件目录 + ports/types/具体适配器；工具保持一工具一目录 |
| Config System | `config_system.rs` | `config_system/{mod,constants,types,ports,validator,service,resolver,helpers}.rs` |
| Runtime Config | `runtime_config.rs` | `runtime_config/{mod,types,readers,resolver}.rs` |
| RPC | `rpc.rs` | `rpc/{mod,constants,state,response,service}.rs` + `handlers/{mod,system,project,session,controller,events,turn,config}.rs` |
| Persistence | `persistence/{mod,entities,mappers,migrations,repositories}.rs` | `entities/<table>.rs`、`mappers/<aggregate>.rs`、`migrations/{runner,common,baseline,seeds/}`、`repositories/<aggregate>.rs`、`database.rs`；过渡期 `store/` 门面已在后续无兼容治理中删除（见 `docs/research/20261225-component-reuse-audit.md`） |
| Protocol | `oc-protocol/src/types.rs` | `types/{mod,system,session,event,tool,agent,turn,config}.rs` |
| Agent 状态机 | `oc-agent/src/lib.rs` | `{lib,settings,types,state_machine,error}.rs` |

## 4. 行为兼容与不变量

1. 所有原有公共导出路径保持兼容（`oc_protocol::*`、`oc_core::harness::*`、`oc_core::config_system::*`、`oc_core::harness::tools::*` 等）。
2. SeaORM 实体表名/列名、基线表结构与种子默认值保持一致；重构只移动/拆分文件，不改变 DDL 语义（后续正式稳定前收敛为单一 baseline）。
3. `AgentRun` 状态迁移、预算、ticket 归属/唯一性校验、取消与序列化行为保持不变。
4. 策略匹配优先级、护栏、审批绑定、工具执行管线顺序、上下文压缩切点与摘要行为保持不变。
5. 测试断言未放宽；仅按场景移动并拆分测试文件。

## 5. 验证结果

- `cargo fmt --all`
- `cargo clippy --workspace --all-targets --offline -- -D warnings`（零警告）
- `cargo test --workspace --offline`（全量通过）
- `cargo xtask schema --check`（协议 Schema 无漂移）
- `cargo xtask check`（格式、Clippy、全量测试、文档构建全部通过）
- `git diff --check`（无空白错误）
- 规模扫描：生产 `.rs` 全部 ≤ 300 行、生产函数体全部 ≤ 50 行；测试 `.rs` 全部 ≤ 500 行；生产代码无 `#[cfg(test)]`。
