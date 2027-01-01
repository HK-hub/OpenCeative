# ADR-0054：服务端长尾能力补齐（第一批）

- 状态：已接受（2027-01-01）
- 关联调研：`docs/research/20270101-longtail-harness-completion.md`
- 关联设计：`docs/design/harness/45-长尾能力补齐（服务端）.md`

## 背景

`docs/design/harness/README.md` 的非客户端“尚待后续阶段”仍包含 OTLP 日志桥接、Cron update/无人值守审批、模型感知 tokenizer、压缩评测集、microVM 出口治理、MCP 设备码/元数据文档、cassette 跨平台规范化。这些能力分散在 Provider、可观测、沙箱、MCP 与 Cron 领域，且部分配置键需要进入配置中心与种子。

## 决策

1. **Tokenizer**：在 `provider/token_count.rs` 引入 `TiktokenEncoding::for_model`，按模型族选择 `tiktoken-rs` 编码（o200k_base/o200k_harmony/cl100k_base/p50k_base/r50k_base）；保留 Provider 精确计数端口，不宣称覆盖所有厂商精确分词。
2. **OTLP Logs**：启用 `opentelemetry`/`opentelemetry_sdk`/`opentelemetry-otlp` 的 `logs` feature，新增 `opentelemetry-appender-tracing = "=0.33.1"` 与 `tracing-subscriber = "=0.3.24"`，在现有 `OtelTelemetry` 内构建 `/v1/logs` exporter 与 tracing 桥接；`Once` 保证只安装一次，`OtelGuard` 同步关闭。
3. **microVM 出口**：`SandboxPolicy` 新增 `microvm_egress_allow`/`microvm_egress_proxy`/`microvm_guest_agent_path` 并严格校验；`KataBackend` 注入环境变量与只读 guest agent 资产，资产缺失 fail closed。
4. **MCP OAuth**：新增 `DeviceCode` 流程与 `client_metadata_url`/`device_authorization_url`/`token_url`/`device_poll_interval_ms` 配置；按 RFC 8628 轮询并复用 `PersistentOAuthStore`；`mcp/config` 拆分为 `config/mod.rs` + `config/oauth.rs`。
5. **Cron**：新增 `cron.update` RPC 与 `cron_update` 工具，`CronScheduler::update` 以 CAS 更新并唤醒 worker（`Notify`）；新增 `cron.unattended_approval`（`inherit|deny|allow`，默认 `deny`）与 `UnattendedApprovalGateway`，仅作用于 Cron 唤醒。
6. **配置与协议**：新增 4 个配置键进入常量、种子与 `base_settings` 解析（配置总数 224→228）；`oc-protocol` 新增 `CronUpdateParams/CronUpdateResult` 并重新生成 schema；`PROTOCOL_VERSION` 保持 `0.1.0`。
7. **评测/规范化**：新增 `evals/compaction/cases.json` 与 `tests/compaction_eval_suite.rs`；cassette 增加平台/shell 占位符与 CRLF 归一。

## 备选方案

- 引入第三方统一 tokenizer/计费 SDK：Rust 生态无官方多厂商统一精确实现，且增加网络与密钥依赖；不采用。
- 设备码调用外部 crate：未找到维护良好的 Rust MCP 设备码实现，按 RFC 8628 薄编排并复用 `reqwest`/`rmcp` 类型是更小风险；不采用新依赖。
- Cron 无人值守默认 `inherit`：会让无人值守任务在无人审批时挂起或意外放行；默认 `deny` 为 fail-closed，不采用 `inherit` 作为默认。

## 后果

- 正面：非客户端长尾项第一批闭环；tokenizer/OTLP/沙箱/MCP/Cron 行为都有配置与测试支撑；保持模块化单体依赖方向与单一基线。
- 风险/剩余：Claude/Gemini 等精确 token 计数仍依赖 Provider API；microVM 出口白名单为环境与代理层治理，强隔离依赖 Kata 网络策略；持久 PTY supervisor、ACP/Sidecar、Cron 事件触发、基准与夜间作业留待下一批。
