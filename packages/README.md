# TypeScript Packages

状态：工程骨架阶段创建；当前仅保留包边界说明。

- `protocol/`：由 `oc-protocol` JSON Schema 生成的 TypeScript 类型与薄 RPC 客户端。
- `ui/`：shadcn/ui 基础组件、主题 token 与通用 UI 基础，不依赖业务协议。

生成文件禁止手改；包依赖方向由规范与自动化检查强制。
