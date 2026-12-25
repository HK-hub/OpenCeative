# 交付与安全（与 AGENTS.md 同步）

- 提交格式 `type(scope): 中文摘要`；提交聚焦单一问题；禁止提交密钥、数据库、构建产物与 IDE 配置。
- 完成前运行 `cargo fmt --all`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`cargo xtask check`。
- 禁止日志、错误、测试快照包含 Secret/Token/Cookie/完整请求头；凭据只存 `credential:` 引用。
- 本地 IPC 仅限命名管道/Unix socket；回环 WS 绑定 `127.0.0.1` 并用随机 Token；Electron 必须 `contextIsolation: true`、`nodeIntegration: false`、`sandbox: true`、CSP 与 preload 白名单。
- Web UI 只用 shadcn/ui + Tailwind + Radix；先检索 shadcn 官网/兼容 registry（如 AI Elements）/`packages/ui`，禁止自造基础件或其他 UI 框架；首期必须支持 Light/Dark 与 `zh-CN`/`en-US`，文案走 i18n key。
- `references/` 只读，不修改、不提交、不复制源码。
