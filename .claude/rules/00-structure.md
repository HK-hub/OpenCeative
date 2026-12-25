# 目录与组件粒度（与 AGENTS.md 同步）

- 每个组件、工具、算法、适配器独占文件或目录，遵循单一职责；禁止上帝文件。
- 生产 `.rs` 文件 ≤ 400 行（目标 ≤ 300），测试文件 ≤ 500 行；函数体 ≤ 50 行；控制流嵌套 ≤ 4 层；参数 ≤ 5 个。
- `mod.rs` 只做模块说明、`mod` 声明与 re-export；超限必须拆目录。
- 内置工具一工具一目录：`crates/oc-core/src/harness/tools/<tool>/mod.rs` 实现 `Tool`；共享辅助在 `tools/support/`；注册在 `tools/registry.rs`。
- Harness 组件按领域建目录：`provider/`、`policy/`、`driver/`、`execution/`、`compaction/`、`mcp/`、`search/`、`tool_executor/` 等；目录内按 ports/types/实现拆分。
- Core 非 Harness 模块同样按职责拆目录：`config_system/`、`runtime_config/`、`rpc/`（handlers 按领域）、`infrastructure/persistence/`（entities 按表、mappers/repositories 按聚合、migrations 为单一 `baseline` + 领域化 `seeds/`、store 门面按职责）；`oc-protocol/src/types/` 按协议域拆分；`oc-agent` 拆为 `settings/types/error/state_machine`。
- `mod.rs` 只做模块说明、声明与 re-export；`Store` 等门面只转发，禁止存放业务状态。
- 所有跨组件依赖与可替换算法必须是 trait/port；工具注入 `WorkspaceFs`、`SearchBackend`、`ExecutionEnvironment`，禁止直接 `std::fs`/`std::process`。
- 组合根只做装配与注入；领域层不得直接构造基础设施类型。
