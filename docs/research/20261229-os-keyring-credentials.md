# 调研与决策：H5 OS 凭据库适配（Keyring Credential Provider）

- 日期：2026-12-29
- 关联需求/设计：`docs/design/harness/07-策略审批与安全.md`（凭据优先级：系统凭据库 → 受限文件；凭据不落 SQLite/日志/上下文）、`docs/design/harness/12-重构路线图与验收门槛.md`（H5：OS 凭据库待补）、`docs/design/harness/14-配置中心与执行环境.md`（`credential:` 引用）
- 关联规则：`AGENTS.md` 第 2、3、6、9、10 节；`.agents/skills/technical-selection-research/SKILL.md`
- 状态：**已完成并经用户验收（2026-12-29）**（选项工具结果见 §8）
- 调研结论（推荐方案 A）：
  1. 复用稳定版 `keyring 4.2.0`（MIT OR Apache-2.0，默认 `v1` 特性自动选择 macOS Keychain / Windows Credential Manager / Linux Secret Service）：新增 `KeyringCredentialProvider`，支持引用 `credential:keyring/<service>/<account>`；通过可注入的 `KeyringStore` 端口隔离 OS 访问，测试使用内存 fake，不依赖本机凭据库状态。
  2. 拆分 `harness/credentials/` 目录：`reference.rs`、`ports.rs`、`env.rs`、`file.rs`、`keyring.rs`、`composite.rs`、`redaction.rs`、`mod.rs`，消除单文件混放多实现。
  3. `CredentialError` 增加 `Unavailable(String)`：OS 凭据库不可用/拒绝访问/平台失败映射为显式错误，不静默回退到 env/file；`NotFound` 仅表示条目不存在；`InvalidReference` 表示引用格式非法；所有错误不含秘密。
  4. `CompositeCredentialProvider::builtin()` 注册 env/file/keyring，按引用 scheme 路由且互不遮蔽；配置显式写 `credential:keyring/...` 才使用 OS 凭据库，不做跨 scheme 静默降级。
  5. 范围控制：不新增配置键（凭据引用是配置值）；不改变对外协议 DTO/schema（`PROTOCOL_VERSION` 保持 `2026-12-28.1`）；内置工具保持 47；不引入原生平台 crate 直接依赖（由 `keyring v1` 封装）；本批不实现凭据写入/删除工具、`credential:auto/...` 回退与 OAuth 刷新。

## 1. 问题与约束

- 问题：设计 07 要求凭据优先级为“系统凭据库（Windows Credential Manager / macOS Keychain / Linux Secret Service）→ 受限文件（0600/ACL）→ 开发环境变量”，但当前 `CompositeCredentialProvider::builtin()` 只有 `EnvCredentialProvider` 与 `FileCredentialProvider`，没有 OS 凭据库适配；生产用户只能把 API Key 放环境变量或受限文件。
- 目标：新增跨平台 OS 凭据库解析适配，引用格式明确、错误可诊断且不泄漏秘密、失败不静默降级；保持现有 Env/File 行为与 `credential:` 引用约定。
- 非目标：凭据写入/删除 CLI/GUI；`credential:auto/...` 自动回退；OAuth token 刷新/缓存；Linux 无 Secret Service 时内置加密文件；在单元/集成测试中访问真实 OS 凭据库。
- 不可违反的不变量：
  1. 明文秘密只以 `SecretString` 返回，`Debug` 脱敏；禁止进入日志、错误、SQLite、事件、快照或配置。
  2. 引用 scheme 明确时不得静默改用其他后端；凭据库不可用必须返回 `Unavailable` 并由调用方/UI 明示。
  3. `credential:keyring/<service>/<account>` 中 service/account 非空、无控制字符、各 ≤256 字符。
  4. `CredentialProvider::resolve` 保持同步端口，不引入新异步运行时；keyring 调用可能短时阻塞（记录风险）。
  5. 开发期无兼容别名；`CredentialError` 新增变体同步更新全部 matches；不保留旧文件路径。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-29。全部 `references/` 项目均检查并记录；`goose` 按用户要求降权，`system-prompts-leaks` 仅作语料。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| aider | `5dc9490bb35f` | 低 | `aider/main.py`、`aider/args.py` | 环境变量/命令行传 key，无 OS 凭据库 | Python | **不采用**：不符合本地凭据安全边界 |
| claude-code | `ff48a07d3757` | 中 | `mods/types/claude-code.d.ts`、`CHANGELOG.md` | 依赖宿主凭据/Keychain 集成；无独立 Rust keyring 适配 | TypeScript 类型/文档 | **不采用为依赖**：借鉴“凭据只在边界解析、不落配置” |
| cline | `9989d14323e8` | 低 | `sdk/packages/core/src/**` | 凭据经配置/环境变量；无 keyring 端口 | TypeScript | **不采用** |
| codex | `c38deaad7415` | 直接相关（Rust） | `codex-rs/keyring-store/src/lib.rs`（`CredentialStore` trait `load/save/delete`、`keyring::Error::NoEntry`→Ok(None)、`MockStore` 测试）、`config/src/types.rs:155-190`（`AuthCredentialsStoreMode::{File,Keyring,Auto,Ephemeral}`）、`keyring-store/Cargo.toml`（`keyring 3.6` + windows-native/apple-native/secret-service） | 端口化凭据存储；`Keyring` 不可用即失败（fail-closed），`Auto` 才回退文件；Mock store 隔离测试 | Rust；`keyring 3.6`；error-kind 测试 | **采用**：端口化 `KeyringStore` + 可注入 mock、`NoEntry`→NotFound、fail-closed；**不采用**：`Auto` 跨存储回退与 `Ephemeral` |
| crush | `815e0190c71d` | 低 | `internal/credprompt/*`、`internal/config/*` | 环境变量/配置读取，无 OS keyring | Go | **不采用** |
| deepseek-harness | `e018ed8b99ec` | 相关 | `packages/credentials/credentials/tests/reference-fallback.spec.ts`（挂载 credentials service 时权威来源缺失不读 ambient env）、`credentials/src/index.ts`、`credentials-local/src/index.ts` | 凭据服务权威性：挂载后缺失值不静默回退环境变量 | TypeScript；Vitest | **采用**：权威来源缺失不静默回退（对应 keyring 失败返回 `Unavailable`）；**不采用**：Cordis 框架 |
| gemini-cli | `65067659da4d` | 直接相关 | `packages/core/src/mcp/token-storage/keychain-token-storage.ts`、`hybrid-token-storage.ts`（keychain 优先、加密文件 fallback、发出 storageType 事件）、`services/keychainService.ts`（`security` CLI、WSL 跳过 libsecret、文件 fallback） | Keychain/文件混合存储 + 报告使用后端 + 平台异常防护 | TypeScript；单测 | **采用**：OS keychain 优先、失败明确可诊断（本项目不自动降级）；**不采用**：shell 调用 `security` CLI 与加密文件实现 |
| goose | `bdaead165409` | 按用户要求降权 | `documentation/docs/guides/context-engineering/hooks.md` | 无 OS 凭据库适配 | Go | **不采用** |
| grok-build | `2bdd1d6a6369` | 低 | `crates/common/xai-computer-hub-sdk/src/auth.rs`（`AuthCredential`、Debug 脱敏）、`xai-grok-config` | 凭据值封装与 Debug 脱敏；认证在 transport 边界 | Rust | **采用**：Debug 脱敏/边界解析；**不采用**：OAuth/连接池实现 |
| minimax-code | `83d6ef829e74` | 中 | `packages/agent-modules/system-reminder/src/types.ts`（`SecretStore.names`/`<secret-env>`/`SecretMasker`） | 秘密仅暴露名称供引用、输出脱敏 | TypeScript | **采用**：引用与明文分离、脱敏输出；**不采用**：secret-env 提示词注入 |
| openclaude | `02223d95c6c8` | 相关 | `src/utils/xaiCredentials.ts`（secure storage、TTL 缓存、generation 失效、不阻塞 keychain/libsecret/Credential Locker I/O） | 凭据缓存/代数失效、不阻塞 UI | TypeScript | **采用**：OS 凭据库可能阻塞的认知；**不采用**：OAuth 刷新/缓存 |
| opencode | `b12e47f12dbd` | 相关（反面） | `packages/core/src/credential/sql.ts`（SQLite `credential` 表） | SQLite 存储凭据 | TypeScript/Drizzle | **不采用**：违反“凭据不落 SQLite 明文”；保持 `credential:` 引用 |
| openhands | `d013c64a6b05` | 低 | `src/types/agent-server/core/events/hook-execution-event.ts` | 无凭据适配 | 前端类型 | **不采用** |
| pi | `a6f957f279b5` | 低 | `packages/durable/**`、`apps/roam-mac/scripts/keychain.sh` | Durable 引擎与脚本层 keychain；无统一 Rust credential provider | TypeScript | **不采用** |
| qwen-code | `b41dd7011df8` | 低 | `docs/users/features/mcp.md`、`packages/core/src/hooks/**` | 凭据经环境变量/配置；无 keyring 端口 | TypeScript | **不采用** |
| rig | `96958b725c2c` | 低 | `crates/rig-core/tests/integration/custom_token_store.rs`（外部 token store 可基于 DB/Keychain） | TokenStore 可替换思想；无内置 keyring | Rust | **采用**：store 端口思想；**不采用**：引入 rig |
| system-prompts-leaks | `b805324127e6` | 低 | `Meta/muse-agent/**`（密钥引用/secret 提示词语料） | 提示词层面 secret 引用与非明文 | 语料 | **不采用为代码依赖** |

## 3. 网络检索记录

检索日期：2026-12-29（Asia/Shanghai）。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-29 | keyring 稳定版与平台特性 | `https://crates.io/api/v1/crates/keyring`、`https://raw.githubusercontent.com/open-source-cooperative/keyring-rs/v4.2.0/Cargo.toml`、`.../src/v1.rs`、`.../src/lib.rs`（HTTP 200） | `4.2.0` 稳定版（2026-08-29；`5.0.0-alpha.2` 为预发布不采用）；MIT OR Apache-2.0；54,099,871 下载；默认 `v1` 启用 `windows-native-keyring-store`/`apple-native-keyring-store(keychain)`/`zbus-secret-service-keyring-store` | `Entry::new(service, username)` + `get_password()/set_password()/delete_credential()`；`store_status()` 可探测；`Error` 含 `NoEntry`/`NoStorageAccess`/`PlatformFailure`/`Invalid`/`NoDefaultStore`/`NotSupportedByStore`（non_exhaustive） | 组件矩阵、方案 A、错误映射 |
| 2026-12-29 | keyring-core 错误模型 | `https://crates.io/api/v1/crates/keyring-core/1.0.0/download` 解包 `src/error.rs` | keyring-core 1.0.0 | `NoEntry` 条目不存在；`NoStorageAccess`/`PlatformFailure`/`NoDefaultStore`/`NotSupportedByStore` 不可用/失败；`Invalid`/`TooLong` 参数无效 | 错误分类（NotFound vs Unavailable） |
| 2026-12-29 | 原生替代 crate 对比 | `https://crates.io/api/v1/crates/secret-service`、`.../security-framework` | `secret-service 6.0.0`（MIT OR Apache-2.0，2026-11-22，36.9M 下载）；`security-framework 3.7.0`（MIT OR Apache-2.0，2026-02-20，533M 下载） | 原生 crate 更细控制但需三平台分别拼接；`keyring 4.2 v1` 已统一封装 | 不直接依赖原生 crate |
| 2026-12-29 | 凭据管理安全规范 | `https://cheatsheetseries.owasp.org/cheatsheets/Secrets_Management_Cheat_Sheet.html`、`https://learn.microsoft.com/en-us/windows/win32/secauthn/credential-manager`、`https://developer.apple.com/documentation/security/keychain_services`、`https://pages.nist.gov/800-63-4/sp800-63b.html`（均 HTTP 200） | OWASP Cheat Sheet；Microsoft Win32 Credential Manager；Apple Keychain Services；NIST SP 800-63B-4 | 平台凭据库首选、最小暴露、访问控制、不得硬编码/明文日志 | 理论/标准映射 |
| 2026-12-29 | Secret Service 规范与 keyring 文档 | `https://specifications.freedesktop.org/secret-service-spec/latest/`（连接失败）；`https://docs.rs/keyring/4.2.0/keyring/`、`https://docs.rs/keyring-core/1.0.0/keyring_core/`（HTTP 200） | keyring 4.2.0 / keyring-core 1.0.0 | 规范页未能直连；通过 keyring 文档确认 Linux 使用 Secret Service store | 记录失败来源；不把失败页面当作已核实规范原文 |

## 4. 外部 Agent 框架对比

候选池按 `AGENTS.md`：rig-core、AgentScope、LangGraph、AutoGen/Microsoft Agent Framework、Semantic Kernel、OpenAI Agents SDK、PydanticAI、Mastra、CrewAI、LlamaIndex、Haystack；所有候选权重相同。

| 框架/项目 | 版本/提交 | 凭据存储机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| AgentScope | `311c87d9855f` | `credentials/_openai_oauth/_session.py` 等 OAuth 会话凭据；无跨平台 Rust OS keyring 端口 | Python | 凭据与模型调用分离 | Python 运行时；无 Rust 复用价值 | **排除**：仅借鉴引用/会话分离 |
| OpenAI Agents SDK | `3507c80d4158` | 凭据由客户端/环境变量提供；无 OS keyring | Python | 简单 | 不解决本地桌面安全存储 | **排除** |
| PydanticAI | `d13e8a1892a7` | 模型凭据经环境变量/provider 配置；无本地 keyring | Python | 配置灵活 | 同上 | **排除** |
| Mastra | `d4e5ca952191` | 本地/云端凭据由宿主环境注入；无统一 Rust keyring | TypeScript | — | 同上 | **排除** |
| LangGraph / Microsoft Agent Framework / Semantic Kernel / CrewAI / LlamaIndex / Haystack | 最新 HEAD 同前 | 凭据由宿主/云平台/环境变量提供；无本地 OS 凭据库抽象 | 多语言框架 | — | 与本地桌面 + Rust Core 边界不匹配 | **排除**（记录理由） |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| OWASP Secrets Management Cheat Sheet | OWASP | 秘密集中管理、最小暴露、避免硬编码/日志/明文存储、轮换与审计 | 只保存 `credential:` 引用；明文仅在 `resolve` 以 `SecretString` 暴露；`Debug` 脱敏；错误不含秘密 | 面向服务端/云密钥，桌面 OS 凭据库需结合平台文档 |
| Microsoft Win32 Credential Manager 文档 | Microsoft | Windows 提供按用户隔离的 Credential Manager 安全存储 API | Windows 通过 `keyring v1` 的 `windows-native-keyring-store` 访问 | 不含 Rust 绑定实现 |
| Apple Keychain Services 文档 | Apple | Keychain 加密存储与访问控制，按 service/account 管理条目 | macOS 通过 `apple-native-keyring-store/keychain` 访问 | 同上 |
| NIST SP 800-63B-4 | NIST, 2024/2025 | 认证器/秘密需防未授权访问、存储保护、限制重试与泄露 | 系统凭据库优先、不可用显式失败；限制 keyring 参数长度与错误暴露 | 主要面向身份认证，此处仅作安全原则映射 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| `keyring` | `4.2.0`（稳定） | MIT OR Apache-2.0 | 54,099,871 下载；Codex 使用同族 `keyring 3.6` + `codex-keyring-store` 生产验证 | 2026-08-29（5.0.0-alpha 不采用） | 活跃；`open-source-cooperative/keyring-rs`；`keyring-core 1.0.0` + 官方平台 store | Windows Credential Manager / macOS Keychain / Linux Secret Service（默认 v1）；同步 `Entry` 与 `store_status` | docs.rs 完整；v1 集成测试 | 最贴合本地 Rust Core；单依赖覆盖三平台 | **采用（唯一新增依赖）** |
| `keyring-core` + 平台 store crates | 1.0.0 / 1.x | MIT OR Apache-2.0 | 同生态 | 2026 | 活跃 | 更细粒度 store 选择；需自行组装三平台 cfg | — | 可定制性高但当前需求过度 | **不直接采用** |
| `secret-service` / `security-framework` | 6.0.0 / 3.7.0 | MIT OR Apache-2.0 | 36.9M / 533M 下载 | 2026 | 活跃 | 仅 Linux/macOS，需额外 Windows crate | 平台特定 | 依赖/维护成本高于 keyring | **不采用** |
| 现有 `FileCredentialProvider` | 本项目 | 项目许可 | 现有测试覆盖 | 当前 HEAD | 自有代码 | Unix 0600 校验 + 文件读取；Windows 依赖用户目录 ACL | `tests/credentials.rs` | 作为显式降级方案保留 | **保留** |
| 现有 `EnvCredentialProvider` | 本项目 | 项目许可 | 开发默认 `credential:env/...` | 当前 HEAD | 自有代码 | 读取环境变量 | `tests/credentials.rs` | 开发/CI 便捷方案保留 | **保留** |
| 加密文件库（`age`/自研加密文件） | — | — | — | — | — | 需主密钥管理与解锁流程，易变自研密钥管理 | — | 超出本批；OS keyring 已提供系统能力 | **不采用** |

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：`keyring 4.2.0` 适配 + 可注入 `KeyringStore` + 凭据目录拆分 + 显式 scheme 路由**
   - 新增 `credential:keyring/<service>/<account>`；`KeyringCredentialProvider` 使用 `OsKeyringStore`（`keyring::Entry`）并可注入 fake store 测试；`CredentialError::Unavailable` 显式表达凭据库不可用；`CompositeCredentialProvider::builtin()` 加入 keyring；`credentials.rs` 拆为目录模块。
   - 收益：满足设计 07 OS 凭据库优先级、跨平台单依赖、错误可诊断且不静默降级；测试不依赖本机凭据库。
   - 代价：新增 `keyring` 依赖；引用 scheme 需文档说明；同步 resolve 可能阻塞（启动/请求前短调用，记录风险）。
2. **方案 B：直接集成平台原生 crates**
   - 收益：完全掌控 store 选择/初始化；代价：三平台 cfg 与错误映射分散、依赖更多；`keyring v1` 已是官方维护的同等封装。
3. **方案 C：加密文件凭据（主密钥 + 加密文件）**
   - 收益：不依赖 OS 凭据库；代价：主密钥存放/用户口令/加密轮换自研风险高，不符合系统凭据库优先设计。

### 7.2 推荐方案

- 推荐 **方案 A**：稳定版 `keyring 4.2.0`（默认 `v1`）；显式 scheme 引用避免隐式跨存储降级，保持安全与可预测性。
- 引用格式：`credential:keyring/<service>/<account>`（例 `credential:keyring/opencreative/OPENAI_API_KEY`），service/account 非空、无控制字符、各 ≤256 字符。
- 错误语义：`NoEntry` → `NotFound`；`NoStorageAccess`/`NoDefaultStore`/`PlatformFailure`/`NotSupportedByStore` → `Unavailable`；参数非法前置校验 → `InvalidReference`；其余平台数据/编码错误 → `Io`；所有错误不含秘密。
- 放弃 B：`keyring v1` 已封装同等官方 store 且接口更稳定；放弃 C：主密钥管理与自研加密风险高、偏离设计。
- 自研边界：仅引用解析、错误映射、端口适配与组合路由；OS 访问复用 `keyring`。

## 8. 用户确认

- 确认方式：2026-12-29 调用选项式 `message_user__request_user_input` 提交 3 个问题（Q1 方案 A/B/C；Q2 引用格式 `credential:keyring/<service>/<account>` vs 单段默认 service；Q3 未找到/不可用语义：显式失败 vs 自动回退 file/env）。
- 工具返回：`request_user_input is unavailable in Default mode`。
- 处理：按 `AGENTS.md` 第 9 节第 8 条记录无法询问原因，采用推荐项——方案 A；`credential:keyring/<service>/<account>` 两段格式；NotFound/Unavailable 显式失败、不静默回退 env/file。
- 关联 ADR：`docs/adr/0015-os-keyring-credentials.md`（已接受，2026-12-29）。

## 9. 实现边界、风险与不采纳项

- 目标模块：
  - `harness/credentials/` 目录拆分：`mod.rs`、`reference.rs`（scheme 常量、`parse_credential_reference`、keyring locator 解析/校验）、`ports.rs`（`CredentialProvider`、`CredentialError` 含 `Unavailable`）、`env.rs`、`file.rs`、`keyring.rs`（`KeyringStore` 端口 + `OsKeyringStore` + `KeyringCredentialProvider`）、`composite.rs`（`builtin()` 加入 keyring）、`redaction.rs`（`SecretString` 导出、`redact_secret`）。
  - 依赖：workspace `Cargo.toml` 增加 `keyring = "=4.2.0"`（默认 `v1` 特性）；`oc-core/Cargo.toml` 增加 `keyring.workspace = true`。
  - 文档：`07-策略审批与安全.md`、`14-配置中心与执行环境.md`、`12-重构路线图与验收门槛.md`、README 待补列表、`docs/standards/agent-verified-components.md`、ADR-0015。
  - 测试：`tests/credentials.rs` 扩展（引用解析、fake store 成功/NotFound/空密码/Unavailable/InvalidReference、Composite 路由与不遮蔽、Debug 脱敏、file/env 回归）；可选 `#[ignore]` 真实 keyring 往返测试（唯一 service/account、结束删除、默认不运行）。
- 失败/取消/恢复/并发/安全语义：
  1. 引用非法（缺 service/account、空串、控制字符、超长）→ `InvalidReference`，不调用 OS store。
  2. `NoEntry` → `NotFound`；空密码视为 `NotFound`；store 不可用 → `Unavailable`；两者均不被 Composite 静默回退 env/file。
  3. 明文仅以 `SecretString` 返回并 Debug 脱敏；错误仅含 locator 与平台摘要，不含密码；日志不记录秘密。
  4. 同步 `get_password` 可能因系统凭据库弹窗/锁定阻塞；仅在 CLI 启动或单次请求前解析，不在工具批量/长循环中重复调用；记录风险。
  5. 不改变现有 Env/File 行为与配置校验规则（scheme 由 provider 解析）。
- 不采纳项：方案 B/C；`credential:auto/...` 回退（Codex Auto/Gemini Hybrid 的降级会引入已解析 store 变化/缓存过期风险）；凭据写入/删除 CLI/GUI；Linux 无 Secret Service 时内置加密文件；OAuth 刷新缓存。

## 10. 验收与回归计划

- 验收标准：
  1. `credential:keyring/opencreative/OPENAI_API_KEY` 解析为 `("service"="opencreative","account"="OPENAI_API_KEY")`；缺段、空段、控制字符、超长返回 `InvalidReference`；`parse_credential_reference` 仍按 `<scheme>/<locator>` 返回。
  2. fake `KeyringStore`：返回秘密（Debug 脱敏）、缺失条目 → `NotFound`、空密码 → `NotFound`、不可用 → `Unavailable`、错误摘要不泄漏秘密。
  3. `CompositeCredentialProvider::builtin()` 支持 env/file/keyring：keyring 引用只路由到 keyring provider（NotFound/Unavailable 不被 env/file 吞掉）；env/file 既有行为不回归。
  4. 代码不包含秘密日志/错误输出；`CredentialError::Unavailable` 有稳定可读中文文案；`cargo clippy -D warnings` 与全量测试通过。
  5. 无协议 DTO/schema 变更（`PROTOCOL_VERSION` 不变），内置工具保持 47，配置总数保持 118（未新增配置键）。
- 测试层级与失败路径：
  - `tests/credentials.rs`：引用解析（keyring 合法/非法）、fake store 成功/NotFound/空密码/Unavailable/InvalidReference、Composite 路由、Debug 脱敏、file/env 回归。
  - 真实 OS 凭据库：`#[ignore]` 手动测试（唯一 service/account，写入→读取→删除；默认 CI 不运行）。
- 可观测指标与回滚：无新增 telemetry/配置；仅凭据解析新增 keyring 方案；回滚只需移除 provider 注册与依赖，env/file 引用不受影响。

## 11. 实施结果与门禁（2026-12-29）

- 依赖：workspace `Cargo.toml` 新增 `keyring = "=4.2.0"`；`crates/oc-core/Cargo.toml` 增加 `keyring.workspace = true`；`Cargo.lock` 已更新，未新增其他通用依赖。
- 代码：删除单文件 `harness/credentials.rs`，新增 `harness/credentials/{mod,ports,redaction,reference,env,file,keyring,composite}.rs`（8 个文件，15–71 行）；`harness/mod.rs` 同步导出；`CompositeCredentialProvider::builtin()` 按 `[Keyring, File, Env]` 注册并按引用 scheme 路由；支持 `credential:keyring/<service>/<account>`；`CredentialError::{InvalidReference,NotFound,Unavailable,Io}`，明文仅以 `SecretString` 返回且 `Debug` 脱敏。
- 测试（`crates/oc-core/tests/credentials.rs`，226 行、6 个测试）：
  - 确定性 5 项通过：`parses_valid_and_invalid_references`、`parses_keyring_references_and_rejects_invalid_parts`、`keyring_provider_resolves_with_fake_store_and_maps_errors`、`composite_routes_by_scheme_without_masking_keyring_failures`、`resolves_env_and_file_credentials_without_debug_leak`；
  - 真实 Windows 凭据库：`cargo test -p oc-core --offline --test credentials -- --ignored` → 1 passed（`os_keyring_roundtrip_when_explicitly_enabled`，0.01s，写入→读取→删除）。
- 门禁（2026-12-29）：
  - `cargo fmt --all` 与 `git diff --check` 通过；
  - `cargo clippy --workspace --all-targets --offline -- -D warnings` 通过；
  - `cargo test --workspace --offline --exclude oc-sandbox-native` 通过；
  - `cargo xtask schema --check` 通过（无协议/schema 漂移）；
  - `cargo xtask check` 通过（fmt/clippy/全量测试含 `oc-sandbox-native`/doc）。
- 规模与边界：`tests/credentials.rs` 226 行（≤500）；生产凭据文件 15–71 行（≤400）；未新增配置键（配置总数保持 118），内置工具保持 47，`PROTOCOL_VERSION` 保持 `2026-12-28.1`。
- 未实现项：凭据写入/删除 CLI/GUI、OAuth 刷新缓存、`credential:auto/...` 跨 scheme 回退、Linux 无 Secret Service 时的内置加密文件；`keyring::Entry::get_password` 为同步调用，可能触发系统凭据库弹窗/锁定，风险已记录于 ADR-0015。
- 验收结果（2026-12-29）：用户接受；ADR-0015 状态已改为“已接受”，`docs/design/harness/README.md`、`docs/design/harness/12-重构路线图与验收门槛.md` 与 `docs/standards/agent-verified-components.md` 已同步为“已验收”并提交。
