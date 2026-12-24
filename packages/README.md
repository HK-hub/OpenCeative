# TypeScript Packages

当前已落地 `packages/protocol/schema/protocol.schema.json`（由 `cargo xtask schema` 生成）。TypeScript 类型、薄客户端与共享 UI 在客户端原型评审后创建。

- `protocol/`：由 `oc-protocol` JSON Schema 生成的 TypeScript 类型与薄 RPC 客户端。
- `ui/`：shadcn/ui 基础组件、主题 token 与通用 UI 基础，不依赖业务协议。

生成文件禁止手改；包依赖方向由规范与自动化检查强制。
