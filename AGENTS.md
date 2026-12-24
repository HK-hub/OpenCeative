# OpenCreative Agent Rules

本文件是所有自动化编码 Agent 的入口。开始修改前必须阅读：

- `docs/rules/README.md`
- `docs/rules/definition-of-done.md`
- 与目标目录相关的 `docs/standards/` 文档

## 不可违反的规则

1. 规范与架构边界先于功能代码；不得绕过分层依赖。
2. 文档、ADR、规则与提交信息使用中文；代码标识符、公开 API、代码注释使用英文。
3. `oc-protocol` 是协议类型唯一事实源；生成的 JSON Schema 与 TypeScript 文件禁止手改。
4. `oc-agent` 必须保持无 IO、可序列化、可恢复；网络、文件、SQLite、Tokio IO 只能出现在 `oc-core` 或适配层。
5. Electron Renderer 禁止 Node 集成；只能通过 preload 白名单 API 访问主进程能力。
6. 不记录密钥、Token 或完整凭据；错误信息必须可诊断但不泄密。
7. 不引入 Bevy ECS，不复制 rig 的源代码；只参考其设计模式并用本项目类型重新实现。
8. 修改协议、公共 trait、依赖方向、目录结构或持久化不变量前，先补 ADR/RFC。
9. 新代码必须附带对应层级的测试；无法自动验证的规则必须在评审中明确说明。
10. 完成后运行 `cargo xtask check`；若因环境缺少工具无法运行，必须在交付说明中写明。

## 常用命令

以下命令在工程骨架落地后启用；当前阶段只维护文档与仓库结构。

```powershell
cargo xtask schema
pnpm --filter @opencreative/protocol generate
cargo xtask check
```

更细的规则见 `docs/rules/`，规范解释见 `docs/standards/`。
