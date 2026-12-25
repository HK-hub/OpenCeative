# 调研：Harness 现有实现“重复造轮子”审计与开源组件替换

- 日期：2026-12-25
- 关联规范：`docs/rules/README.md` 第 17 条、`docs/standards/rust.md`（依赖复用与自研边界）
- 审计范围：`crates/oc-core/src/harness/**`、`crates/oc-core/src/ipc.rs`、`crates/oc-client/src/lib.rs`
- 结论：发现 6 处通用基础能力自研，已全部替换为成熟开源 crate；领域算法/安全边界保留自研并记录理由

## 问题与约束

1. 用户要求检查此前 Harness 组件、逻辑、算法与实现是否存在“自己造轮子”而不复用高 star / 官方 SDK 的情况，有则改之。
2. 约束：保持现有公共端口（`ToolSchemaValidator`、`HttpTransport`、`ToolRegistry`、`CredentialProvider` 等）与行为兼容；不引入不符合许可证或过度沉重的依赖；不复制第三方源码。
3. 审计以“通用协议/格式/算法是否已有主流 Rust 实现”为标准；纯领域编排（Agent Loop、审批绑定、压缩策略、策略引擎）不属于轮子。

## 审计结果与替换清单

| 组件 | 审计前实现 | 是否轮子 | 处理 | 采用组件（版本 / 许可证） |
|---|---|---|---|---|
| 工具参数 Schema 校验 `tool_schema.rs` | 手写 JSON Schema 子集（`type`/`required`/`additionalProperties`/`items`/`enum`） | 是 | 替换为完整 JSON Schema 校验器；支持 `$ref`、`oneOf`/`anyOf`、数值/字符串约束与 Draft 2020-12 等 | `jsonschema =0.67.0`（MIT，关闭 `resolve-http`/`resolve-file` 等网络与重型默认特性） |
| glob 匹配 `tools.rs` / `glob_match` | 手写 `*`/`?`/`**` 递归匹配（每个文件重新解析模式） | 是 | 先替换为 `globset`，随后在搜索工具升级中改用 ripgrep 的 `ignore::OverrideBuilder`（内部基于 globset），与 `rg --glob` 语义一致 | `ignore =0.4.35`（Unlicense OR MIT，传递依赖 `globset`/`walkdir`） |
| 工作区文件遍历 `collect_workspace_files` | 手写 `read_dir` + 栈 DFS | 是 | 最终替换为 `ignore::WalkBuilder`（ripgrep 遍历器），遵循 `.gitignore`/`.ignore`/`.rgignore` 并跳过 `.git`，替代上一轮的 `walkdir` 直接依赖 | `ignore =0.4.35`（Unlicense OR MIT） |
| SSE 帧解析 `provider/sse.rs` | 手写按行缓冲区、`event:`/`data:`/注释/CRLF/多行拼接解码器 | 是 | 帧解析替换为 `sse-stream`（与官方 `rmcp` 同款）；保留 1 MiB 单事件上限保护（`sse-stream` 不内置上限）与取消/桥接逻辑 | `sse-stream =0.2.6`（MIT OR Apache-2.0，与 `rmcp` 复用同一版本） |
| IPC 行帧 `ipc.rs` / `oc-client` | 手写 `BufReader::read_line` + 手工追加 `\n` 与读后长度检查 | 是 | 服务端/客户端统一改用 `Framed + LinesCodec::new_with_max_length`；`MAX_IPC_FRAME_BYTES` 收敛到 `oc-protocol`；修复超长无换行帧在检查前已无界分配的问题 | `tokio-util =0.7.20` `codec`（MIT） |
| 密钥包装 `credentials.rs` | 自研 `SecretString`（仅 `Debug` 脱敏，无内存清零） | 是 | 直接复用 `secrecy::SecretString`/`ExposeSecret`，获得 `zeroize` 内存清理与脱敏 `Debug`；检索/脱敏函数保留 | `secrecy =0.10.3`（Apache-2.0 OR MIT） |
| 传输字节块 `provider/transport.rs` | `Vec<u8>` 每块复制 | 否（适配层） | 改为 `bytes::Bytes` 零拷贝承接 `reqwest` 流，并与 `sse-stream` 的 `Buf` 要求对齐 | `bytes 1.12.2`（MIT，已在依赖图中） |

## 评估后保留自研的项与理由

| 组件 | 保留理由 |
|---|---|
| `provider/retry.rs`（`RetryPolicy`/`RetryingProvider`） | 深度耦合 `ProviderError` 分类、`Retry-After` 覆盖、可注入 `Clock` 的确定性抖动与取消语义；Codex/Goose/DeepSeek 也采用同类领域策略。限流与熔断已分别改用成熟 crate `governor 0.10.4` 与 `atomic-circuit-breaker 16.0.0`，重试保留 port 适配。 |
| `context` Token 估算 | 已替换为 `TiktokenTokenEstimator`（Goose 已验证的 `tiktoken-rs 0.12.1` `o200k_base` + `lru 0.19.2` 有界缓存）；`TokenEstimator` 端口保留用于后续 Anthropic/厂商 tokenizer。 |
| `policy.rs` / `tools.rs` 工作区路径边界 | `canonicalize` + 拒绝 `..` + 逐级解析缺失路径 + 前缀校验是安全不变量本身，依赖标准库最可控；第三方路径库不能替代该安全策略。 |
| `driver.rs`、`compaction.rs`、`approval.rs`、`tool_executor.rs`、`mcp/` | 领域状态机、审批绑定、压缩/切点算法、工具执行管线与 MCP 配置/会话缓存是产品差异化逻辑，非通用基础件。 |
| `telemetry.rs` 内存遥测 | 按路线图 H6 迁移 OTel；当前保留内存实现与 `TelemetrySink` 端口，避免在未接 OTel 前引入重型依赖。 |
| `tool_executor.rs` `arguments_digest` | 使用 `ring` 做 SHA-256，5 行十六进制编码不构成“造轮子”；保持与审批绑定摘要格式稳定。 |
| `transport.rs` Retry-After 解析 | 复用 Codex/Rig 已验证的 `httpdate 1.0.3`，支持秒、HTTP-date 与 `x-ms-retry-after-ms`；不保留手写日期解析。 |

## 关键验证

- `crates/oc-core/src/harness/tool_schema.rs`：不再包含自研 schema 递归校验与内联测试；校验失败信息带实例路径，schema 自身非法时单独报告。
- `crates/oc-core/tests/harness_pipeline.rs`：新增 `json_schema_validator_supports_refs_and_reports_instance_path`（覆盖 `$defs`/`$ref`、`minimum`、`/options/limit` 路径与非法 schema）与 `provider_sse_bridge_handles_crlf_comments_multiline_and_split_chunks`（替代原 `SseDecoder` 内联单测，覆盖 CRLF、注释、多行 `data` 与 7 字节切片）。
- `crates/oc-core/src/harness/tools.rs`：`glob_and_grep_tools_search_workspace` 扩展覆盖 `**/*.rs` 零层目录匹配与非法 glob 模式报错。
- `crates/oc-core/tests/ipc_roundtrip.rs` 与 `crates/oc-core/tests/mcp_client.rs`：全部既有测试保持通过（IPC 行帧与 MCP SSE/stdio 行为不回归）。

## 实现边界与后续项

- 不复制任何第三方源码；仅通过公开 API 使用上述 crate。
- `jsonschema` 仅启用本地校验能力（默认特性关闭），不启用 HTTP/文件 `$ref` 解析，避免工具 schema 触发外部网络请求。
- 后续改进（不阻塞当前）：Anthropic/厂商专属 tokenizer 适配器（H3）、OTel 迁移（H6）；Token 估算与 Retry-After HTTP-date 已分别按 Goose 与 Codex/Rig 实证落地。
- 后续升级：`grep`/`glob` 的 `globset`/`walkdir` 方案已进一步替换为 ripgrep 引擎（`ignore` + `grep-searcher` + `grep-regex`），详见 `docs/research/20261225-ripgrep-search-tools.md`。
- 目录说明：本记录中的 `harness/tools.rs`、`policy.rs`、`tool_executor.rs` 等路径为审计当时路径；全量目录化重构后分别迁移到 `harness/tools/<tool>/`、`harness/policy/`、`harness/tool_executor/` 等目录，文件职责与依赖替换结论不变，见 `docs/research/20261225-harness-module-refactor.md`。
