# ADR-0001：采用 OpenCreative v3 技术基线

- 状态：接受
- 日期：2026-12-24
- 决策者：OpenCreative 团队
- 取代：v2 决策记录中的 D-01、D-03、D-09、D-10、D-11、D-12、D-13、D-14、D-15

## 背景

v2 基线面向本机 Web 应用，锁定 NestJS、Drizzle、PostgreSQL、REST + socket.io，并明确排除 Electron 与 SQLite。随后产品目标调整为全平台个人本地超级智能体，提供桌面端、TUI、CLI 与 Agent SDK，并明确采用 Rust 统一本地运行时。

## 决策

采用 `docs/design/v3/` 作为新最高基线：

- Rust Core + SQLite 本地运行，按需拉起、可多客户端附着。
- Electron + React + shadcn 为首个桌面客户端。
- 原生 JSON-RPC + ACP 适配边界，MCP 作为 v1 外部工具协议。
- 单内核 + 模式能力包，吸收 rig 设计模式但独立实现，不引入 Bevy ECS。
- v2 文档原样归档，仅通过本 ADR 与 v3 决策记录声明取代关系。

## 后果

- 现有 v2 文档不再作为实现依据。
- v3 决策、规范与代码生成链路成为唯一事实源。
- 需要持续维护协议生成、架构依赖与安全门禁。

## 验证

- v3 文档索引与决策记录。
- `cargo xtask check` 与协议漂移检查。
