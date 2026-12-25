# OpenCreative Agent Rules

本文件是所有自动化编码 Agent 的入口。开始修改前必须阅读：

- `docs/rules/README.md`
- `docs/rules/definition-of-done.md`
- 与目标目录相关的 `docs/standards/` 文档

## 不可违反的规则

1. 规范与架构边界先于功能代码；不得绕过分层依赖。
2. 文档、ADR、规则、代码注释与提交信息使用中文；代码标识符与公开 API 名称使用英文。
3. `oc-protocol` 是协议类型唯一事实源；生成的 JSON Schema 与 TypeScript 文件禁止手改。
4. `oc-agent` 必须保持无 IO、可序列化、可恢复；网络、文件、SQLite、Tokio IO 只能出现在 `oc-core` 或适配层。
5. Electron Renderer 禁止 Node 集成；只能通过 preload 白名单 API 访问主进程能力。
6. 不记录密钥、Token 或完整凭据；错误信息必须可诊断但不泄密。
7. 不引入 Bevy ECS，不复制 rig 的源代码；只参考其设计模式并用本项目类型重新实现。
8. 修改协议、公共 trait、依赖方向、目录结构或持久化不变量前，先补 ADR/RFC。
9. 新代码必须附带对应层级的测试；无法自动验证的规则必须在评审中明确说明。
10. 完成后运行 `cargo xtask check`；若因环境缺少工具无法运行，必须在交付说明中写明。
11. 设计任何关键技术、关键组件或实现细节前，必须先按 `docs/rules/reference-research.md` 调研 `references/` 中的相关项目；先输出实现事实与对比表，再用选项式提问让用户决定方案。
12. `references/` 是只读参考目录，已忽略 Git；不得从中复制代码、修改其工作树或把第三方源码带入产品。
13. Web 前端必须全部使用 shadcn/ui 体系；开发前先检索 shadcn 官网 Blocks/Registry 与可信兼容包（如 AI Elements），优先复用 Chat、Prompt Input、AI Message、File、Model Select、Session List 等组合，缺失时只用 shadcn 原子组件组合，禁止自造基础件或其他 UI 框架。
14. 首期 Web 前端必须支持 Light/Dark 主题与 `zh-CN` / `en-US` 切换；主题使用 shadcn CSS variables，语言控件使用 shadcn DropdownMenu/Select，所有可见文案走 i18n key。
15. 代码注释与文档不是可选项：模块、公开 API、复杂状态/并发/事务/安全逻辑必须有中文注释说明意图与不变量；遵守 `docs/standards/comments.md`，并保持 `missing_docs` 与 clippy 检查通过。
16. 禁止在生产代码散落魔法字符串与魔法数字：领域标识/协议常量用 `const` 或枚举，可调参数进入带类型、带默认值、带校验的配置结构，并为未来 Agent Settings / 用户与项目覆盖预留边界；遵守 `docs/standards/constants-and-config.md`。
17. 任何 Harness 组件、流程或算法的设计与修改，必须先有 `docs/design/harness/` 中经用户审核通过的技术方案；未审核前代码冻结。所有 Harness 组件边界、外部依赖与可替换算法必须通过 trait/port/strategy 抽象，详见 `docs/rules/harness-design-gate.md`。
18. 所有数据库操作必须使用 SeaORM 实体与查询构建器，遵循 DDD 分层：应用层只依赖 `domain::repositories` 接口，`infrastructure::persistence` 内按 entities → mappers → repositories 组织；禁止在仓储层之外手写 SQL 或直接使用 ORM/连接类型，迁移使用 sea-query DDL Builder 向前追加，详见 `docs/adr/0003-seaorm-ddd-persistence.md`。
19. 测试代码必须集中聚合：集成/契约/端到端测试放 `tests/<domain>.rs` 或独立测试 crate，白盒单元测试放 `src/testing/` 模块树，公共 fixture/fake 放 `tests/common/` 或 `oc-testkit`；禁止在每个生产 `.rs` 文件底部堆叠大段 `#[cfg(test)] mod tests`，详见 `docs/standards/testing.md`。
20. 优先复用官方/高 star 开源 SDK、crate 与工具包：新增协议、传输、解析、CLI/TUI、UI 等通用能力前，必须先检索并对比候选（维护活跃度、许可证、版本覆盖、安全、抽象匹配），能复用不自研（如 MCP 采用官方 `rmcp`）；确需自研时必须在调研记录或 ADR 中说明原因，详见 `docs/standards/rust.md` 与 `docs/rules/reference-research.md`。

## 常用命令

```powershell
cargo xtask schema
cargo xtask schema --check
cargo xtask check
```

更细的规则见 `docs/rules/`，规范解释见 `docs/standards/`。

## Web UI 强制入口

任何 Renderer、页面、布局、业务组件或 `packages/ui` 改动前，必须阅读：

- `docs/rules/frontend-ui.md`
- `docs/standards/shadcn-ui.md`
- `docs/standards/react-electron.md`

## 参考项目优先

涉及协议、Agent 循环、上下文压缩、Provider、工具/审批、扩展、存储、TUI/桌面架构、测试与发布等设计时：

1. 先查 `scripts/agent-references.json` 与 `docs/references/agent-projects.md`。
2. 阅读 `references/<project>/` 中的实际源码、架构文档、测试与配置，不只依据 README 或印象。
3. 输出对比表，列明机制、接口/数据流、失败模式、取舍与证据文件；必要时写入 `docs/research/`。
4. 给出推荐选项与代价，再通过选项式 ask-user-question 询问；未获确认前不得把高影响假设写进实现。
5. 方案确定后更新 ADR/RFC，独立实现；参考文献只用于研究与设计对照。
