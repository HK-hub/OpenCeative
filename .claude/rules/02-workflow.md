# 交付与安全（与 AGENTS.md 同步）

- 提交格式 `type(scope): 中文摘要`；提交聚焦单一问题；禁止提交密钥、数据库、构建产物与 IDE 配置。
- 每个完成的功能组件/模块/方案/算法验证通过后立即独立 commit；开始下一单元前检查 `git status --short`，若上一单元已完成且验证通过但未提交，必须自动 commit 现有未提交内容；未完成/失败/归属不明的改动不得带入下一单元，禁止大杂烩提交与提交半成品。
- 完成前运行 `cargo fmt --all`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`cargo xtask check`。
- 任何新组件/增强开始编码前：加载 `technical-selection-research` Skill → 遍历 `references/` 全部项目并记录相关/排除原因与源码证据 → 实际网络检索至少 3 个外部 Agent 框架（候选池含 AgentScope、rig-core 等，权重相同）、官方文档、releases/安全公告与理论/论文 → 完成参考 Agent/理论/开源组件成熟度对比表 → 提供选项并用 ask-user-question 确认 → 写 `docs/research/` 与必要 ADR/RFC → 再实施并补失败/取消/恢复/安全测试；不得跳过调研或提交 demo 级实现。
- 完整流程固定为“开始前检查与自动提交 → 探查 → 对比 → 自我否定批评 → research → 选项确认 → 对齐设计 → 对齐实施 → 验证自审 → 小步提交”；自我否定批评必须检查反例、失败路径、更简单替代、重复造轮子、过度设计、依赖/许可证/供应链、安全/并发/恢复/平台与遗漏接线，并写入调研记录；实施必须接入真实调用链、注册、配置、事件、测试与文档，禁止孤立组件。
- 禁止为内部旧方案保留兼容：不新增兼容别名/门面/旧表/旧字段/旧配置键/双读双写；重构直接修改调用方并删除旧实现，旧数据库/旧快照由版本校验拒绝。0.x 开发期 `PROTOCOL_VERSION` 固定为 `0.1.0`，破坏性协议变更直接更新 schema/生成物并删除旧实现，禁止递增版本号。
- 禁止日志、错误、测试快照包含 Secret/Token/Cookie/完整请求头；凭据只存 `credential:` 引用。
- 本地 IPC 仅限命名管道/Unix socket；回环 WS 绑定 `127.0.0.1` 并用随机 Token；Electron 必须 `contextIsolation: true`、`nodeIntegration: false`、`sandbox: true`、CSP 与 preload 白名单。
- Web UI 只用 shadcn/ui + Tailwind + Radix；先检索 shadcn 官网/兼容 registry（如 AI Elements）/`packages/ui`，禁止自造基础件或其他 UI 框架；首期必须支持 Light/Dark 与 `zh-CN`/`en-US`，文案走 i18n key。
- `references/` 只读，不修改、不提交、不复制源码。
- 项目 Skill 同步维护：`.agents/skills/technical-selection-research/SKILL.md`、`.claude/skills/technical-selection-research/SKILL.md`、`.opencode/skills/technical-selection-research/SKILL.md` 必须保持逐字一致；修改流程规则时同步更新 Skill。
