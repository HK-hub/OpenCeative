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
| 参考项目调研前置 | `docs/rules/reference-research.md`、`docs/standards/research.md` | 调研记录、对比表、选项式确认 |
| 依赖复用与自研边界 | `docs/standards/rust.md`、`docs/rules/reference-research.md` | 调研记录、ADR、评审 |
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
9. **MUST** 在设计关键细节、关键组件或技术方案前，先探索 `references/` 中相关主流项目，输出对比表与建议，再用选项式提问确认决策。
10. **MUST NOT** 修改 `references/` 中的第三方克隆，也不得复制其源码到产品；调研记录必须引用仓库与提交号。
11. **MUST** Web 前端全部使用 shadcn/ui 体系：先找官网/registry 组合，再找兼容包，最后用 shadcn 原子组件组合；禁止引入其他 UI 框架和自造基础件。
12. **MUST** 首期支持 Light/Dark 主题与 `zh-CN` / `en-US` 切换，并覆盖全部用户可见文案与状态。
13. **MUST** 为模块、公开 API、复杂状态/并发/事务/安全逻辑编写中文注释，说明意图、不变量、失败语义与边界；禁止逐行复述代码、过时注释与注释掉的旧代码。
14. **MUST** 将领域标识、协议方法/能力名、插件/模式/工具 ID 抽为常量或枚举，将预算、超时、分页、重试等可调参数抽为带类型和校验的配置/Agent Settings；禁止在生产逻辑中散落魔法字符串和魔法数字。
15. **MUST** 所有数据库操作采用 SeaORM + DDD：`domain::repositories` 定义接口，`infrastructure::persistence` 内严格区分 entities、mappers、repositories；禁止在仓储之外写 SQL 或引用 ORM/连接类型；迁移用 sea-query DDL Builder 向前追加。
16. **MUST** 测试代码集中聚合：集成/契约测试放 `tests/<domain>.rs` 或独立测试 crate，白盒单元测试放 `src/testing/` 模块树，共享 fixture/fake 放 `tests/common/` 或 `oc-testkit`；禁止在每个生产文件中内嵌大段测试代码，详见 `docs/standards/testing.md`。
17. **MUST** 优先复用成熟开源组件：协议、SDK、传输、序列化、CLI/TUI、UI 等通用能力，先检索并评估官方或高 star、持续维护、许可证兼容的 crate/SDK/工具包；能复用则不自研（如 MCP 采用官方 `rmcp`），并在 `docs/research/` 或 ADR 记录候选对比、版本、许可证与选择理由；仅在无合适组件、许可证/安全不兼容或抽象严重错配时自研。
