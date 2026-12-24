# Definition of Done

一个改动只有在以下条件全部满足时才视为完成：

- [ ] 行为符合对应 v3 决策与规范，没有绕过依赖边界。
- [ ] 公共协议/trait/数据结构变更有 ADR 或 RFC 依据。
- [ ] 新增或修改的行为有单元、集成或端到端测试，并覆盖失败路径。
- [ ] 模块与公开 API 有符合 `docs/standards/comments.md` 的中文注释；复杂不变量、并发/事务与安全边界已说明，无过时或注释掉的代码。
- [ ] 新增领域字符串/阈值已抽为常量、枚举或配置；可调参数有默认值、单位、校验与作用域说明，无魔法字符串/数字。
- [ ] 协议 schema 与 TypeScript 生成物保持同步。
- [ ] 日志与错误信息不包含密钥、Token、完整请求头或用户私密内容。
- [ ] 涉及 Electron 的改动通过安全清单：`contextIsolation: true`、`nodeIntegration: false`、`sandbox: true`、preload 白名单。
- [ ] 涉及 Web UI 的改动已检索 shadcn 官网/兼容 registry，记录采用来源；未自造 shadcn 已提供的基础件，也未引入其他 UI 框架。
- [ ] Web UI 在 Light / Dark 两种主题与 `zh-CN` / `en-US` 两种语言下均验证通过，无硬编码用户文案。
- [ ] 涉及 SQLite 的改动使用迁移、事务和参数化查询，不破坏并发与恢复不变量。
- [ ] `cargo xtask check` 通过，或交付说明明确列出无法执行的原因与替代验证。
- [ ] 文档、规范或 ADR 已随行为同步更新。
- [ ] 提交信息符合中文主题规范，变更范围保持聚焦。
