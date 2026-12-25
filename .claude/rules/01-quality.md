# 质量、测试与复用（与 AGENTS.md 同步）

- 文档、规则、ADR、注释、提交信息用中文；标识符与公开 API 用英文。
- 公开 API 必须有 `///` 文档并通过 `missing_docs` 与 clippy `-D warnings`；模块必须有 `//!` 说明职责、不变量与失败语义。
- 禁止魔法字符串/数字：协议/领域标识用 `const`/枚举；可调参数进入带默认值、单位、校验、作用域的配置并落地数据库配置中心。
- 优先复用官方/高 star、维护活跃、许可证兼容的 SDK/crate；先对比留痕再决定自研；禁止复制第三方源码。
- 测试集中聚合：集成测试在 `tests/<domain>.rs`，白盒在 `src/testing/`，公共夹具在 `tests/common/` 或 `oc-testkit`；禁止生产文件内嵌大段测试。
- 测试必须确定性、覆盖失败/取消/权限/恢复路径；禁止固定 sleep、真实外部网络与真实凭据。
- 改动 Harness 组件前必须有 `docs/design/harness/` 已审核方案与 `docs/research/` 证据；先调研至少 3 个 `references/` 项目。
- 所有数据库访问使用 SeaORM + DDD 分层与 sea-query 向前迁移；禁止仓储外 SQL。
