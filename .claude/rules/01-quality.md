# 质量、测试与复用（与 AGENTS.md 同步）

- 文档、规则、ADR、注释、提交信息用中文；标识符与公开 API 用英文。
- 公开 API 必须有 `///` 文档并通过 `missing_docs` 与 clippy `-D warnings`；模块必须有 `//!` 说明职责、不变量与失败语义。
- 禁止魔法字符串/数字：协议/领域标识用 `const`/枚举；可调参数进入带默认值、单位、校验、作用域的配置并落地数据库配置中心。
- 技术实施优先复用参考 Agent 已验证的同类框架、组件、SDK、依赖包、算法；其次才是官方 SDK 与高 star、持续维护、有生产采用且许可证兼容的开源组件；先网络检索+对比留痕再决定自研；禁止复制第三方源码。清单见 `docs/standards/agent-verified-components.md`。
- 任何模块/组件/算法/架构/协议/存储/UI/依赖落地前必须加载 `technical-selection-research` Skill：遍历 `references/` 全部 Agent 项目并产出源码级对比矩阵（至少 3 个直接相关项目，其余逐项记录排除原因）；必须实际进行网络检索，补充至少 3 个外部 Agent 框架（候选池含 AgentScope、rig-core、LangGraph、AutoGen、Semantic Kernel、OpenAI Agents SDK、PydanticAI、Mastra、CrewAI 等，权重相同）、官方文档、高星仓库 releases/安全公告与前沿论文/标准；记录检索词、日期、URL、版本/提交、论文映射与候选组件成熟度矩阵；禁止凭记忆选型。
- 参考 Agent 或成熟开源组件已有生产验证方案时必须优先复用，不得只吸收理念后另写同等基础实现；仅当无合适组件、许可证/安全不合规或抽象严重错配时自研，并用 ADR 记录不可复用证据。
- 开发阶段禁止任何内部兼容：不得保留兼容别名/兼容门面/旧类型名、旧表/旧字段/旧配置键、双读双写或兼容反序列化；同一概念只允许一个规范名称与定义，重构直接替换全部调用方并删除旧实现。
- 禁止在已有成熟 crate/SDK/工具时自研协议、解析、渲染、调度、重试、凭据、OTel 等通用能力；禁止 demo/玩具实现与只覆盖 happy path 的代码，必须有失败/取消/超时/恢复/安全测试。
- 测试集中聚合：集成测试在 `tests/<domain>.rs`，白盒在 `src/testing/`，公共夹具在 `tests/common/` 或 `oc-testkit`；禁止生产文件内嵌大段测试。
- 测试必须确定性、覆盖失败/取消/权限/恢复路径；禁止固定 sleep、真实外部网络与真实凭据。
- 改动 Harness 组件前必须有 `docs/design/harness/` 已审核方案与 `docs/research/` 证据；必须先完成 `references/` 全量项目调研、外部网络检索、理论/论文映射与候选成熟度对比。
- 所有数据库访问使用 SeaORM + DDD 分层与 sea-query 向前迁移；禁止仓储外 SQL。
- 新增/升级通用依赖前检查参考 Agent 的 `Cargo.toml`/`package.json`/`go.mod` 与 `docs/standards/agent-verified-components.md`，并通过网络核对最新版本、维护、许可证与安全公告；若参考 Agent 未采用，必须在 `docs/research/` 记录不选原因。
