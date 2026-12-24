# Apps

客户端入口目录。当前阶段不包含客户端代码。

- `desktop/`：等待 UI 原型评审后实现 Electron + React + shadcn 桌面端。
- `tui/`：协议 v1 冻结后实现 Rust `ratatui + crossterm` TUI。

客户端不得绕过 `oc-protocol` / `oc-client` 直接链接 Core 内部模块。
