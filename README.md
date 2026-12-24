# OpenCreative

OpenCreative 是面向个人开发者的本地超级智能体，目标是以同一套 Agent 内核承载 code、work、design、team 等模式，并通过桌面端、TUI、CLI 与 Agent SDK 使用。

当前仓库处于 v3 架构与需求基线阶段：先固定产品需求、架构边界、研发规范与仓库结构；客户端代码与 UI 实现将在原型评审通过后启动。

## 文档入口

- [v3 技术基线](docs/design/v3/README.md)
- [v3 产品需求](docs/requirements/README.md)
- [仓库架构与阶段边界](docs/design/v3/06-仓库架构与阶段边界.md)
- [强制规则](docs/rules/README.md)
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
```

## 当前阶段

- 已建立 monorepo 目录边界、治理规则、v3 架构与产品需求文档。
- 尚未创建 Rust workspace、TypeScript workspace、Electron/TUI 客户端代码。
- 桌面端 UI 以 `docs/design/prototypes/` 中评审通过的原型为前置输入。

首个 alpha 的范围与验收标准见 [alpha 范围](docs/design/v3/04-alpha范围与验收.md)。
