# Rust Crates

状态：工程骨架阶段创建；当前仅保留架构边界说明。

依赖顺序：`oc-protocol` → `oc-agent` → `oc-core` → `oc-cli`；`oc-plugin-api` 只依赖协议与基础类型；`oc-client` 只依赖协议。

任何实际 crate 在创建时必须同时加入 workspace lint、依赖边界检查与对应测试，不得先写业务再补规范。
