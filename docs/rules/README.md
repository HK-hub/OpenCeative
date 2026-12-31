# OpenCreative 强制规则

本目录定义人与自动化 Agent 必须遵守的规则。规范解释位于 `docs/standards/`，本目录只保留可执行的约束。

## 关键字

- **MUST**：合并前必须满足，违反即阻断。
- **SHOULD**：默认满足；偏离时必须在 PR 中说明原因。
- **MAY**：可选做法。

## 规则清单

| 规则 | 文档 | 执行方式 |
|---|---|---|
| 架构边界与依赖方向 | `docs/standards/architecture.md` | Cargo 依赖图、dependency-cruiser、评审 |
| 模块粒度与目录结构 | `docs/standards/architecture.md`、`docs/standards/rust.md` | 评审、文件/函数行数检查 |
| Rust 编码规范 | `docs/standards/rust.md` | rustfmt、clippy、workspace lint |
| TypeScript 编码规范 | `docs/standards/typescript.md` | tsc strict、ESLint、Prettier |
| 代码注释与文档规范 | `docs/standards/comments.md` | `missing_docs`、clippy `-D warnings`、评审 |
| 常量与配置规范 | `docs/standards/constants-and-config.md` | 评审、类型检查、配置校验测试 |
| React 与 Electron 规范 | `docs/standards/react-electron.md` | ESLint、类型检查、安全清单 |
| shadcn/ui 前端规范 | `docs/rules/frontend-ui.md`、`docs/standards/shadcn-ui.md` | 依赖检查、组件检索记录、主题/语言矩阵测试 |
| SQLite 与迁移规范 | `docs/standards/sqlite.md`、`docs/adr/0003-seaorm-ddd-persistence.md` | 依赖图、仓储契约测试、分层扫描 |
| 协议与兼容规范 | `docs/standards/protocol.md` | schema 生成与漂移检查 |
| 测试规范 | `docs/standards/testing.md` | Vitest、Playwright、Cargo test |
| 安全与凭据规范 | `docs/standards/security.md` | 密钥扫描、安全评审 |
| Git 与评审规范 | `docs/standards/git.md` | PR 模板、CI 必过项 |
| 技术选型与实施前调研前置（本地全量 + 网络检索 + 理论/论文） | `docs/rules/reference-research.md`、`docs/standards/research.md`、`docs/research/0000-template.md` | 项目 Skill、调研记录、检索日志、论文映射、选项式确认 |
| 端到端流程与少量多次提交 | `.agents/skills/technical-selection-research/SKILL.md`、`docs/rules/reference-research.md`、`docs/standards/git.md` | 探查/对比/自我否定批评/research/对齐实施、单元 commit、下一单元前自动提交 |
| 依赖复用与自研边界 | `docs/standards/rust.md`、`docs/rules/reference-research.md` | 调研记录、ADR、评审 |
| 主流 Agent 已验证组件优先 | `docs/standards/agent-verified-components.md`、`docs/rules/reference-research.md` | 调研记录、依赖对比表、评审 |
| 无内部兼容与单一命名 | `docs/standards/rust.md`、`docs/standards/architecture.md`、`docs/standards/sqlite.md` | 代码扫描、评审、旧库拒绝测试 |
| 完成定义 | `docs/rules/definition-of-done.md` | 评审清单 |
| Harness 技术方案审核门禁 | `docs/rules/harness-design-gate.md`、`docs/design/harness/` | 用户审核状态、方案完整性检查 |

## 基线规则

1. **MUST** 先读相关规范，再修改代码；规则冲突时以更具体目录的规则为准。
2. **MUST** 保持依赖只指向内层：协议/领域类型不依赖运行时与 UI。
3. **MUST** 用项目自己的类型与实现吸收外部设计；禁止复制第三方源码。
4. **MUST** 在修改公共契约前更新 ADR/RFC，并同步生成物。
5. **MUST** 为失败路径、权限边界和恢复路径编写测试。
6. **MUST NOT** 在日志、错误、测试快照或提交中写入密钥与凭据。
7. **MUST NOT** 在 Renderer 启用 Node 集成或暴露未白名单的 IPC。
8. **SHOULD** 优先删除重复抽象；新增通用层必须有至少两个真实调用方。
9. **MUST** 在设计关键细节、关键组件或技术方案前，先遍历调研 `references/` 全部 Agent 项目（逐项记录相关/排除理由，至少 3 个直接相关项目源码级证据），并实际网络检索外部 Agent 框架、官方规范、高星组件 releases/安全公告与相关前沿论文；输出含理论映射与组件成熟度的对比表与建议，再用选项式提问确认决策；禁止未调研直接编码。
10. **MUST NOT** 修改 `references/` 中的第三方克隆，也不得复制其源码到产品；调研记录必须引用仓库与提交号。
11. **MUST** Web 前端全部使用 shadcn/ui 体系：先找官网/registry 组合，再找兼容包，最后用 shadcn 原子组件组合；禁止引入其他 UI 框架和自造基础件。
12. **MUST** 首期支持 Light/Dark 主题与 `zh-CN` / `en-US` 切换，并覆盖全部用户可见文案与状态。
13. **MUST** 为模块、公开 API、复杂状态/并发/事务/安全逻辑编写中文注释，说明意图、不变量、失败语义与边界；禁止逐行复述代码、过时注释与注释掉的旧代码。
14. **MUST** 将领域标识、协议方法/能力名、插件/模式/工具 ID 抽为常量或枚举，将预算、超时、分页、重试等可调参数抽为带类型和校验的配置/Agent Settings；禁止在生产逻辑中散落魔法字符串和魔法数字。
15. **MUST** 所有数据库操作采用 SeaORM + DDD：`domain::repositories` 定义接口，`infrastructure::persistence` 内严格区分 entities、mappers、repositories；禁止在仓储之外写 SQL 或引用 ORM/连接类型；迁移用 sea-query DDL Builder 向前追加。
16. **MUST** 测试代码集中聚合：集成/契约测试放 `tests/<domain>.rs` 或独立测试 crate，白盒单元测试放 `src/testing/` 模块树，共享 fixture/fake 放 `tests/common/` 或 `oc-testkit`；禁止在每个生产文件中内嵌大段测试代码；测试文件 ≤ 500 行，超长按子域或场景拆分，共享夹具拆到 `tests/common/<domain>/`。
17. **MUST** 优先复用参考 Agent 已验证的同类框架、组件、SDK、依赖包、算法；其次复用官方或高 star、持续维护、许可证兼容的 crate/SDK/工具包；能复用则不自研（如 MCP 采用官方 `rmcp`、Retry-After 日期解析采用 `httpdate`、Token 估算采用 `tiktoken-rs`），并在 `docs/research/` 或 ADR 记录参考项目证据、候选对比、版本、许可证与选择理由；仅在无合适组件、许可证/安全不兼容或抽象严重错配时自研。
18. **MUST** 组件、工具、算法、适配器单一职责并独立成文件或目录；单个生产 `.rs` 文件不得超过 400 行（目标 ≤ 300 行），测试文件不得超过 500 行，函数/方法体不得超过 50 行，控制流嵌套不得超过 4 层，参数不得超过 5 个；超限必须在继续修改前拆分目录或抽取辅助函数/配置结构体。
19. **MUST** 内置工具按「功能类别目录 + 一工具一文件」组织：`crates/oc-core/src/harness/tools/<category>/<tool>.rs` 实现 `Tool`（类别入口 `mod.rs` 只做声明与 re-export；单工具类别可用 `<tool>/mod.rs`），禁止把同类多个工具各自提升为顶层目录；共享辅助放 `tools/support/`，注册放 `tools/registry.rs`；Harness 组件按领域目录（`provider/`、`policy/`、`driver/`、`execution/`、`compaction/`、`mcp/`、`search/`、`tool_executor/` 等）拆分；Core 非 Harness 模块同样目录化（`config_system/`、`runtime_config/`、`rpc/handlers/*`、`persistence/{entities,mappers,migrations,repositories,store}/`），`oc-protocol/src/types/` 按协议域拆分，`oc-agent` 按状态机职责拆分；`mod.rs` 只做模块说明、模块声明与 re-export；禁止把多个工具、Provider、处理器或算法堆进同一个文件。
20. **MUST** 跨组件依赖与可替换算法必须使用 trait/port/strategy 并通过组合根构造器注入；文件工具注入 `WorkspaceFs`、搜索工具注入 `SearchBackend`、命令工具使用 `ExecutionEnvironment`；工具与领域层禁止直接调用 `std::fs`、`std::process`、全局单例或环境变量。
21. **MUST** 规则位置保持同步：根目录与嵌套 `AGENTS.md`、`CLAUDE.md`、`.claude/rules/`、`docs/rules/`、`docs/standards/` 必须一致；代码改动必须同步更新受影响规则与文档，禁止只改实现不改规范。
22. **MUST NOT** 在开发阶段保留内部兼容：禁止兼容别名/兼容门面/旧类型名、旧表/旧字段/旧配置键、双读双写、兼容反序列化与“兼容旧调用”的构造器/转发层；同一概念只允许一个规范名称与定义；重构必须同步替换全部调用方并删除旧实现，旧数据库/旧快照由版本校验直接拒绝。对外协议版本协商、MCP 外部协议代际与 OpenAI 兼容端点属于规范兼容，不在禁止范围。0.x 开发期（首次正式发布前）`PROTOCOL_VERSION` 固定为 `0.1.0`，破坏性协议变更直接更新 schema/生成物并删除旧实现，禁止递增版本号。
23. **MUST** 在编码前检查参考 Agent 的依赖清单（`Cargo.toml`/`package.json`/`go.mod`）与 `docs/standards/agent-verified-components.md`；若参考 Agent 已使用同类组件/SDK/算法，优先采用；若参考 Agent 未采用或选型不同，必须在 `docs/research/` 写明实证与原因。
24. **MUST** 在任何模块、组件、算法、架构、协议、存储、UI/TUI/桌面、依赖/SDK 落地前执行项目 Skill `technical-selection-research`：遍历 `references/` 全部项目 + 实际网络检索至少 3 个外部 Agent 框架（候选池含 AgentScope、rig-core 等，权重相同）+ 理论与前沿论文 + 高星开源组件成熟度对比，记录检索日志/URL/版本并完成用户选项确认；禁止凭模型记忆或“先写 demo”跳过调研与已验证组件。
25. **MUST** 按“探查 → 对比 → 自我否定批评 → research → 选项确认 → 对齐设计 → 对齐实施 → 验证自审 → 小步提交”执行每个技术单元；自我否定批评与修订轨迹必须留痕；每个组件/模块/方案/算法验证通过后立即独立 commit；开始下一单元前若上一单元已完成但未提交，必须自动提交现有未提交内容；禁止大杂烩提交与提交不可编译/测试失败的半成品。
