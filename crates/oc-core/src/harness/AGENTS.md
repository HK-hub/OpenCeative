# Harness 目录规则

本目录承载 Agent Loop、Provider、工具、策略审批、上下文压缩、执行环境、搜索、MCP、遥测等 Harness 组件；同时遵守根目录与 `crates/oc-core/AGENTS.md`。

- 修改任何组件、流程或算法前必须有已审核的 `docs/design/harness/` 方案；先对比至少 3 个主流 Agent 项目并留证据。
- 每个组件必须是独立目录或文件并只承担一个职责；`mod.rs` 只做导出与装配；禁止把多个 Provider、多个工具、多个算法塞进同一 `.rs`。
- 生产 `.rs` ≤ 400 行（目标 ≤ 300），函数体 ≤ 50 行，嵌套 ≤ 4 层，参数 ≤ 5 个；超限必须拆分或抽取辅助函数。
- 所有组件边界与可替换算法必须是 trait/port/strategy；具体适配器通过构造器注入；测试必须可注入替身。
- 工具按 `tools/<tool>/mod.rs` 组织并实现 `Tool`；文件工具注入 `WorkspaceFs`，搜索工具注入 `SearchBackend`，命令工具使用 `ExecutionEnvironment`。
- 测试放 `crates/oc-core/tests/<domain>.rs` 或 `src/testing/`；共享夹具放 `tests/common/`，超长时按领域拆到 `tests/common/<domain>/`；生产文件禁止堆叠大段 `#[cfg(test)]`；测试文件 ≤ 500 行，超长按场景拆为 `tests/<domain>_<scenario>.rs`。
- Provider/搜索/SSE/Schema/密钥/IPC 等通用能力必须复用成熟 crate，禁止自研轮子；新增依赖先对比留痕。
- 实施任何组件前必须调研 `references/` 全部相关 Agent 项目（逐一记录相关/排除原因），输出模块设计、模式、算法、依赖/SDK/工具与测试对比表；至少 3 个直接相关项目有源码证据；禁止未调研直接编码，禁止在已有成熟实现时自研通用能力或写 demo 玩具。
