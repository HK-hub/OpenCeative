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
| React 与 Electron 规范 | `docs/standards/react-electron.md` | ESLint、类型检查、安全清单 |
| SQLite 与迁移规范 | `docs/standards/sqlite.md` | 迁移文件评审、存储测试 |
| 协议与兼容规范 | `docs/standards/protocol.md` | schema 生成与漂移检查 |
| 测试规范 | `docs/standards/testing.md` | Vitest、Playwright、Cargo test |
| 安全与凭据规范 | `docs/standards/security.md` | 密钥扫描、安全评审 |
| Git 与评审规范 | `docs/standards/git.md` | PR 模板、CI 必过项 |
| 完成定义 | `docs/rules/definition-of-done.md` | 评审清单 |

## 基线规则

1. **MUST** 先读相关规范，再修改代码；规则冲突时以更具体目录的规则为准。
2. **MUST** 保持依赖只指向内层：协议/领域类型不依赖运行时与 UI。
3. **MUST** 用项目自己的类型与实现吸收外部设计；禁止复制第三方源码。
4. **MUST** 在修改公共契约前更新 ADR/RFC，并同步生成物。
5. **MUST** 为失败路径、权限边界和恢复路径编写测试。
6. **MUST NOT** 在日志、错误、测试快照或提交中写入密钥与凭据。
7. **MUST NOT** 在 Renderer 启用 Node 集成或暴露未白名单的 IPC。
8. **SHOULD** 优先删除重复抽象；新增通用层必须有至少两个真实调用方。
