# @opencreative/protocol

本目录当前只包含由 Rust `oc-protocol` 生成的 JSON Schema 产物：

```text
packages/protocol/schema/protocol.schema.json
```

生成命令：

```powershell
cargo xtask schema
```

`cargo xtask schema --check` 在 CI 与 `cargo xtask check` 中检查生成物是否漂移。TypeScript 类型与薄客户端将在客户端原型评审后按此 schema 生成，生成文件禁止手改。
