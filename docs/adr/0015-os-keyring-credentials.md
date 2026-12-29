# ADR-0015：OS 系统凭据库适配（Keyring Credential Provider）

- 状态：已接受（2026-12-29）
- 日期：2026-12-29
- 决策者：OpenCreative 团队 + 用户方向确认（方案 A；选项工具在 Default 模式不可用，已按规范记录并采用推荐项）
- 取代：无（补全 H5 设计 07 的系统凭据库适配）

## 背景

设计 07 规定凭据优先级为“系统凭据库（Windows Credential Manager / macOS Keychain / Linux Secret Service）→ 受限文件（0600/ACL）→ 开发环境变量”，但当前 `CompositeCredentialProvider::builtin()` 只有 `EnvCredentialProvider` 与 `FileCredentialProvider`，没有 OS 凭据库适配；生产用户只能将 API Key 放环境变量或受限文件。调研见 `docs/research/20261229-os-keyring-credentials.md`：Codex `codex-keyring-store` 使用 `keyring` 3.6 并提供端口化 `CredentialStore` 与 fail-closed `Keyring` 模式；Gemini CLI 以 keychain 优先并报告使用的存储类型；DeepSeek credentials 在权威来源缺失时不回退 ambient env；`keyring` 稳定版 4.2.0（MIT OR Apache-2.0，54M 下载）默认 `v1` 特性封装 Windows/macOS/Linux 三类系统凭据库。本项目采用 `keyring 4.2.0` 适配，不引入原生平台 crate 直接依赖。

## 备选方案

| 方案 | 内容 | 代价 | 结论 |
|---|---|---|---|
| A（推荐） | `keyring 4.2.0` + 可注入 `KeyringStore` 端口 + `credential:keyring/<service>/<account>` + `CredentialError::Unavailable` + 凭据模块目录化 | 新增 `keyring` 依赖；显式 scheme 需文档说明 | **采用** |
| B | 直接依赖 `windows-native-keyring-store`/`security-framework`/`secret-service` 自行拼装 | 三平台 cfg/错误映射分散，依赖更多 | 不采用 |
| C | 仅加密文件凭据（主密钥 + 加密文件） | 主密钥管理/解锁/轮换自研风险高，偏离系统凭据库优先设计 | 不采用 |

## 决策

1. **依赖**：workspace `Cargo.toml` 增加 `keyring = "=4.2.0"`（默认 `v1` 特性）；`oc-core` 引用 `keyring.workspace = true`。
2. **凭据目录拆分**：将 `harness/credentials.rs` 重构为 `harness/credentials/`：
   - `reference.rs`：`CREDENTIAL_REF_SCHEME`/`CREDENTIAL_SCHEME_{ENV,FILE,KEYRING}`、`parse_credential_reference`、`parse_keyring_locator`、`MAX_KEYRING_PART_CHARS=256`；
   - `ports.rs`：`CredentialProvider` 端口与 `CredentialError::{InvalidReference,NotFound,Unavailable,Io}`；
   - `env.rs`、`file.rs`：保持既有行为；
   - `keyring.rs`：`KeyringStore` 端口（可注入 fake）、`OsKeyringStore`（`keyring::Entry`）与 `KeyringCredentialProvider`；
   - `composite.rs`：`CompositeCredentialProvider::builtin()` 按 `[Keyring, File, Env]` 注册；按引用 scheme 路由，`InvalidReference` 继续尝试下一个 provider，`NotFound`/`Unavailable` 立即返回，不被其他 provider 掩盖；
   - `redaction.rs`：`SecretString` 导出与 `redact_secret`；
   - `mod.rs`：统一导出，保持 `harness::credentials::*` 与 `harness::mod` 公开 API 名称不变（新增 keyring 类型/常量）。
3. **引用格式**：`credential:keyring/<service>/<account>`（例 `credential:keyring/opencreative/OPENAI_API_KEY`）。service/account 非空、无首尾空白、无控制字符、各 ≤256 字符，且 account 不含 `/`；非法返回 `InvalidReference` 且不访问 OS store。
4. **错误语义**：`keyring::Error::NoEntry` → `NotFound`；空密码视为 `NotFound`；`NoStorageAccess`/`NoDefaultStore`/`PlatformFailure`/`NotSupportedByStore` → `Unavailable`；`Invalid`/`TooLong` → `InvalidReference`；其他编码/数据/歧义错误 → `Io`。错误不含密码明文；明文仅在 `resolve` 返回 `SecretString`（`Debug` 脱敏）。
5. **不静默降级**：引用 scheme 显式；`credential:keyring/...` 缺失或凭据库不可用时不回退 env/file；需要文件/环境变量时显式配置 `credential:file/...` 或 `credential:env/...`。不实现 `credential:auto/...`。
6. **范围**：不新增配置键（凭据引用由现有 `credential_ref` 校验接受 `credential:` 前缀）；不改变对外协议 DTO/schema（`PROTOCOL_VERSION` 保持 `2026-12-28.1`）；内置工具保持 47；配置总数保持 118；不实现凭据写入/删除 CLI/GUI 与 OAuth 刷新缓存。

## 测试与验收

- `tests/credentials.rs`：
  - keyring 引用合法解析与非法输入（缺段、空段、多段、首尾空白、控制字符、超长、错误 scheme）拒绝；
  - fake `KeyringStore`：成功解析（`SecretString` Debug 脱敏）、缺失/空值 → `NotFound`、不可用 → `Unavailable`、非法引用 → `InvalidReference`；
  - Composite 路由：env/keyring 按 scheme 解析，keyring `NotFound`/`Unavailable` 不被 env/file 掩盖；`builtin()` 的 env 路由不触碰 OS store；
  - 真实 OS 凭据库往返测试 `#[ignore]`（唯一 service/account，写入→读取→删除），已显式 `--ignored` 在 Windows Credential Manager 验证通过。
- 既有 env/file/脱敏测试保持通过；`cargo clippy --workspace --all-targets --offline -- -D warnings` 与 `cargo xtask check` 全量通过。

## 后果与风险

- 收益：满足设计 07 的系统凭据库优先/显式失败语义；跨平台单依赖覆盖三类 OS 凭据库；凭据解析错误可区分“不存在/不可用/引用非法”，便于 CLI/UI 展示；测试不依赖本机凭据库。
- 风险/约束：`keyring::Entry::get_password` 为同步调用，系统凭据库弹窗/锁定可能阻塞，应仅在启动或单次请求前解析，不在工具批量/长循环反复调用；Linux 无 Secret Service 或 WSL 环境可能返回 `Unavailable`，需用户显式改用 `credential:file/...` 或 `credential:env/...`；`keyring` 依赖会按目标平台带入对应 store 传递依赖。
- 兼容：开发期无内部兼容别名；`CredentialError` 新增 `Unavailable` 已同步全部 matches；外部 `credential:` 引用格式保持 `<scheme>/<locator>`。
