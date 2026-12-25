# oc-core 目录规则

本目录是唯一组合根与唯一允许持有 IO 适配器的 crate；同时遵守根目录 `AGENTS.md`。

- 领域与应用层只依赖 `domain::repositories`、`harness` 端口 trait；禁止直接引用 `sea_orm`/`sqlx`/`reqwest` 类型。
- 所有文件、网络、搜索、执行、MCP、凭据、时钟、遥测能力必须通过端口注入；组合根 `Harness`/`CoreService` 负责装配默认适配器。
- 每个 Harness 组件按领域目录组织，单文件 ≤ 400 行、函数体 ≤ 50 行；超限必须拆分目录，禁止新增“大杂烩”文件。
- 非 Harness 模块同样按职责目录化：`config_system/`、`runtime_config/`、`rpc/`（handlers 按领域）、`infrastructure/persistence/{entities,mappers,migrations,repositories,store}/`；实体会话表、mapper/仓储按聚合、正式稳定前迁移只维护单一 `baseline` 基线与领域化 `seeds/`，`Store` 门面文件只做转发。
- 内置工具必须位于 `src/harness/tools/<tool>/` 并实现 `Tool`；共享辅助放 `tools/support/`；注册放 `tools/registry.rs`。
- 测试放 `tests/<domain>.rs`；公共夹具与 mock 放 `tests/common/` 或 `tests/common/<domain>/`；生产模块内只允许极小纯函数测试；测试文件 ≤ 500 行，超长按子域或场景拆分。
- 数据库访问遵循 SeaORM + DDD；稳定前单一 baseline 允许破坏性更新，不保留 v2+ 迁移链，旧多版本库必须拒绝并提示重建；多语句写操作必须在仓储内同一事务完成。
