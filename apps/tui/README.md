# Terminal UI（`oc-tui` / `opencreative-tui`）

状态：T1 主流程已实现（2027-01-01）；T2/T3 见 `docs/design/48-TUI客户端架构与实施计划.md`。

- 技术栈：Rust + `ratatui 0.30.2` + `crossterm 0.29.0` + `unicode-width`/`unicode-segmentation`；开发测试使用 `insta` 快照 + ratatui `TestBackend`。
- 依赖方向：`apps/tui -> oc-client -> oc-protocol`，不依赖 `oc-core`，不包含 Agent 内核。
- 运行：`opencreative-tui [--lang zh-CN|en-US] [--theme dark|light] [--database PATH] [--endpoint ...]`；默认通过 `oc-client` 连接既有 Core 或自动拉起同目录 `opencreative-core serve`（随机 Token 经环境变量传递）。
- T1 能力：项目/会话加载与新建、会话切换、流式对话（文本/reasoning/工具卡片）、`stream_reset` 草稿复位、审批弹窗、提问表单（单选/多选/自定义/补充）、模型/模式/Agent 切换、权限模式循环、上下文压缩、`/` 命令、`@` 文件补全（`workspace.search_files`）、`$` 技能补全、中英文与 dark/light 主题、状态栏与转录 pager。
- 国际化：`src/i18n/` 为唯一文案来源——`text_table.rs` 用宏把「键 → 中/英模板」一次展开为 `Text` 枚举与查表函数（不会漏翻译），`LocalizedText` 保存键与参数并在绘制时按当前 locale 渲染，因此副作用层无需持有语言、切换语言不留旧文案；用户可见文案禁止硬编码。
- 权限模式：`src/app/permission_mode.rs` 的 `PermissionMode` 是唯一取值来源（`default/accept_edits/plan/bypass`），命令循环、状态栏与配置写入共用。
- 测试：`tests/update.rs`（reducer/键位/审批/提问/冲突/补全）、`tests/snapshot.rs`（TestBackend + insta 快照）与 `tests/i18n.rs`（双语渲染、占位符替换、权限模式解析）。
