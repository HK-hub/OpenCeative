# 质量、测试与复用（与 AGENTS.md 同步）

- 文档、规则、ADR、注释、提交信息用中文；标识符与公开 API 用英文。
- 公开 API 必须有 `///` 文档并通过 `missing_docs` 与 clippy `-D warnings`；模块必须有 `//!` 说明职责、不变量与失败语义。
- 禁止魔法字符串/数字：协议/领域标识用 `const`/枚举；可调参数进入带默认值、单位、校验、作用域的配置并落地数据库配置中心。
- 技术实施优先复用参考 Agent 已验证的同类框架、组件、SDK、依赖包、算法；其次才是官方 SDK 与高 star、维护活跃、许可证兼容的 crate；先对比留痕再决定自研；禁止复制第三方源码。清单见 `docs/standards/agent-verified-components.md`。
- 实施任何组件前必须遍历调研 `references/` 全部 Agent 项目并产出对比矩阵（设计模式/算法/数据结构/依赖组件/SDK/工具/测试），至少 3 个直接相关项目源码级证据；其余逐一记录排除原因；参考 Agent 已采用成熟组件时必须优先复用，不得只吸收理念后另写同等实现。
- 开发阶段禁止任何内部兼容：不得保留兼容别名/兼容门面/旧类型名、旧表/旧字段/旧配置键、双读双写或兼容反序列化；同一概念只允许一个规范名称与定义，重构直接替换全部调用方并删除旧实现。
- 禁止在已有成熟 crate/SDK/工具时自研协议、解析、渲染、调度、重试、凭据、OTel 等通用能力；禁止 demo/玩具实现与只覆盖 happy path 的代码，必须有失败/取消/超时/恢复/安全测试。
- 测试集中聚合：集成测试在 `tests/<domain>.rs`，白盒在 `src/testing/`，公共夹具在 `tests/common/` 或 `oc-testkit`；禁止生产文件内嵌大段测试。
- 测试必须确定性、覆盖失败/取消/权限/恢复路径；禁止固定 sleep、真实外部网络与真实凭据。
- 改动 Harness 组件前必须有 `docs/design/harness/` 已审核方案与 `docs/research/` 证据；先调研至少 3 个 `references/` 项目。
- 所有数据库访问使用 SeaORM + DDD 分层与 sea-query 向前迁移；禁止仓储外 SQL。
- 新增/升级通用依赖前检查参考 Agent 的 `Cargo.toml`/`package.json`/`go.mod` 与 `docs/standards/agent-verified-components.md`；若参考 Agent 未采用，必须在 `docs/research/` 记录不选原因。
