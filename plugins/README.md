# Plugins

状态：工程骨架阶段创建；当前仅保留能力包边界说明。

第一方插件为编译期 Rust crate，通过 `oc-plugin-api` 注册工具、提示词片段、权限策略与 UI surface 描述；不引入动态库 ABI 或 Bevy ECS。第三方可执行扩展优先走进程外 MCP/ACP/sidecar。
