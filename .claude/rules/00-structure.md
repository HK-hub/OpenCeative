# 目录与组件粒度（与 AGENTS.md 同步）

- 每个组件、工具、算法、适配器独占文件或目录，遵循单一职责；禁止上帝文件。
- 生产 `.rs` 文件 ≤ 400 行（目标 ≤ 300），测试文件 ≤ 500 行；函数体 ≤ 50 行；控制流嵌套 ≤ 4 层；参数 ≤ 5 个。
- `mod.rs` 只做模块说明、`mod` 声明与 re-export；超限必须拆目录。
- 内置工具一工具一目录：`crates/oc-core/src/harness/tools/<tool>/mod.rs` 实现 `Tool`；共享辅助在 `tools/support/`；注册在 `tools/registry.rs`。
- Harness 组件按领域建目录：`provider/`、`policy/`、`driver/`、`execution/`、`compaction/`、`mcp/`、`search/`、`tool_executor/` 等；目录内按 ports/types/实现拆分。
- Core 非 Harness 模块同样按职责拆目录：`config_system/`、`runtime_config/`、`rpc/`（handlers 按领域）、`infrastructure/persistence/`（`database.rs`、entities 按表、mappers/repositories 按聚合、migrations 为单一 `baseline` + 领域化 `seeds/`）；`oc-protocol/src/types/` 按协议域拆分；`oc-agent` 拆为 `settings/types/error/state_machine`。
- `mod.rs` 只做模块说明、声明与 re-export；组合根直接依赖 `Repositories`，禁止再建 `Store` 之类兼容门面或转发层。
- 开发阶段禁止内部兼容：禁止兼容别名/旧类型名、旧表/旧字段/旧配置键、双读双写与兼容分支；同一概念只能有一个规范名称与定义（如统一使用 `StateMachineAgentLoop`，禁止 `AgentDriver` 别名）；重构必须替换全部调用方并删除旧实现。
- 拆分文件与目录按职责/业务命名，禁止 `overlay_`、`common_`、`extra`、`misc`、`utils`、`helper` 等泛前缀；同类组件收入领域目录按业务命名（如 TUI 浮层 `apps/tui/src/ui/modal/{dialog,picker,panel,setting}/` 一文件一浮层，入口 `mod.rs`/`dispatch.rs` 仅装配分发，状态侧对应 `apps/tui/src/app/modal/`）。
- 所有跨组件依赖与可替换算法必须是 trait/port；工具注入 `WorkspaceFs`、`SearchBackend`、`ExecutionEnvironment`，禁止直接 `std::fs`/`std::process`。
- 组合根只做装配与注入；领域层不得直接构造基础设施类型。
