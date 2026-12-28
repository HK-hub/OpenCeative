# OpenCreative

OpenCreative 是面向个人开发者的本地超级智能体，目标是以同一套 Agent 内核承载 code、work、design、team 等模式，并通过桌面端、TUI、CLI 与 Agent SDK 使用。

当前仓库已完成 v3 产品需求、架构边界、研发规范与 Rust Core 运行时：包含协议类型、纯状态机、插件契约、SeaORM + DDD 持久化仓储、本地 IPC、Harness（多协议 Provider 事件流、工具执行管线与护栏、策略/审批/凭据、上下文组装与压缩、运行快照恢复、遥测端口）、数据库配置中心与 `ExecutionEnvironment` 执行环境、CLI 与 schema 生成。桌面端与 TUI 客户端代码仍等待 UI 原型评审。

## 文档入口

- [v3 技术基线](docs/design/v3/README.md)
- [Harness 全组件技术方案（已审核，H1 实施中）](docs/design/harness/README.md)
- [v3 产品需求](docs/requirements/README.md)
- [仓库架构与阶段边界](docs/design/v3/06-仓库架构与阶段边界.md)
- [强制规则](docs/rules/README.md)
- [参考项目调研规则](docs/rules/reference-research.md)
- [研发规范](docs/standards/architecture.md)
- [ADR 索引](docs/adr/README.md)
- [v2 历史基线](docs/design/v2/00-架构转向决策记录.md)（只读归档）

## 仓库结构

```text
apps/                  桌面端与 TUI 入口（当前仅目录说明，不包含客户端代码）
crates/                Rust Core 与协议边界（工程实现阶段创建）
packages/              协议生成物与共享包（工程实现阶段创建）
plugins/               编译期第一方能力包（工程实现阶段创建）
docs/                  架构、ADR、规范、规则与 RFC
references/            第三方 Agent 参考项目（本地只读，已忽略 Git）
```

## 本地检查

```powershell
cargo xtask schema
cargo xtask schema --check
cargo xtask check
```

当前工程骨架仅包含 Rust Core 与协议生成链路；TypeScript/Electron/TUI 客户端待原型评审后实现。涉及任何模块、组件、算法、架构或依赖落地前，必须先执行项目 Skill `technical-selection-research`：全量调研 `references/` 主流实现、网络检索外部 Agent 框架/官方文档/高星组件/前沿论文，形成含理论映射与成熟度矩阵的对比记录并完成用户确认。

首个 alpha 的范围与验收标准见 [alpha 范围](docs/design/v3/04-alpha范围与验收.md)。
