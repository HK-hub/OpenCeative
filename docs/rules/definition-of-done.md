# Definition of Done

一个改动只有在以下条件全部满足时才视为完成：

- [ ] 行为符合对应 v3 决策与规范，没有绕过依赖边界。
- [ ] 公共协议/trait/数据结构变更有 ADR 或 RFC 依据。
- [ ] 新增或修改的行为有单元、集成或端到端测试，并覆盖失败路径。
- [ ] 协议 schema 与 TypeScript 生成物保持同步。
- [ ] 日志与错误信息不包含密钥、Token、完整请求头或用户私密内容。
- [ ] 涉及 Electron 的改动通过安全清单：`contextIsolation: true`、`nodeIntegration: false`、`sandbox: true`、preload 白名单。
- [ ] 涉及 SQLite 的改动使用迁移、事务和参数化查询，不破坏并发与恢复不变量。
- [ ] `cargo xtask check` 通过，或交付说明明确列出无法执行的原因与替代验证。
- [ ] 文档、规范或 ADR 已随行为同步更新。
- [ ] 提交信息符合中文主题规范，变更范围保持聚焦。
