# Plugins

当前已落地第一方 `oc-plugin-code`：通过 `oc-plugin-api` 注册 code 模式能力包、工具集合与 `code-workbench` UI surface 标识。

第一方插件为编译期 Rust crate，不引入动态库 ABI 或 Bevy ECS。第三方可执行扩展优先走进程外 MCP/ACP/sidecar。
