# ADR-0027：Harness 工具能力对齐、溢出闭环与命令护栏加固（Wave 1）

- 状态：已接受（2026-12-30）
- 日期：2026-12-30
- 决策者：OpenCreative 团队
- 调研：`docs/research/20261230-harness-deep-gap-audit.md`
- 设计：`docs/design/harness/18-Tools能力对齐与安全加固.md`

## 背景

与 Claude Code / OpenClaw / OpenCode / Codex 对照审计发现以下高影响差距：

1. `grep` 缺少独立前后上下文、行号开关、偏移分页与多 glob；`glob` 无法按调用指定限额；`read_file` 会把二进制文件按 lossy UTF-8 输出；`edit_file` 不处理 CRLF/LF 差异且允许无变化编辑；`run_command` 无法按次覆盖超时。
2. `DefaultToolResultPolicy` 溢出后仅返回 `spill:<id>`，模型/客户端没有读取完整内容的入口，形成工程闭环缺口。
3. 危险命令护栏只检查结构化 `program/args`，完全忽略 shell `command` 字符串，`rm -rf /`、`sudo shutdown`、`cmd /c rmdir /s` 等不会被护栏拒绝。
4. `todo_write` 缺少 Claude Code 的 `active_form`；`subagent` 无法按次覆盖模型；`load_skill` 无法透传调用参数；`web_fetch` 没有响应缓存。

## 决策

1. **工具参数对齐（保持既有默认语义）**：
   - `grep` 增加 `before_context`/`after_context`/`line_numbers`/`offset`/`head_limit`（默认 250，0 表示安全上限内尽量多）与多 glob；multiline 启用 dot-all；先按安全上限取回并排序再分页；排除常见 VCS 目录。
   - `glob` 增加 `limit`；`read_file` 拒绝 NUL 字节二进制；`edit_file` 拒绝无变化并在精确匹配失败时适配 CRLF/LF；`write_file` 使用原子写并输出新建/覆盖状态；`run_command` 增加 `timeout_ms`（1..=600000）；`load_skill` 增加 `args`；`subagent` 增加 `model`。
   - `TodoItem` 新增可选 `active_form`，同步协议 schema、单一 baseline `session_todos` 列、映射、渲染与校验。
2. **溢出读取闭环**：协议新增 `tools::READ_SPILL = "read_spill"`；新增 `ReadSpillTool`（一工具一目录），分页读取 `SpillRepository` 内容并输出字符范围/下一页 offset；`DefaultToolResultPolicy` 截断后缀提示使用 `read_spill`；默认策略只读放行。
3. **命令护栏加固**：`DangerousCommandGuardrail` 同时解析 `command` 字符串（按 shell 分隔符分段、跳过 `sudo/nohup/time/env` 包装、递归检查 `cmd /c`/`powershell -Command`/`bash -c` 嵌套），拒绝根目录递归删除、高破坏性程序、`del /s`、`rd /s`、`Remove-Item -Recurse`、`dd of=/dev/*`、`--no-preserve-root`；对正常命令（如 `git log --format=oneline`）不误杀。
4. **WebFetch 缓存**：`ReqwestWebFetcher` 增加 15 分钟、64 项 LRU 缓存，键包含 URL/`max_bytes`/`max_chars`/`max_redirects`，仅缓存 <400 响应。
5. **Prompt 工具提示**：工具 section 超过 64 个时追加未列出数量提示。

## 不变式与后果

- `PROTOCOL_VERSION` 保持 `0.1.0`；协议破坏性变更直接更新 schema 并重生成生成物。
- 不新增第三方依赖，继续复用 `ignore`/`grep-*`、`lru`、`regex`、`serde` 与既有端口。
- 内置工具 53 → 54，配置种子保持 163。
- 收益：工具行为、错误反馈与安全护栏明显接近主流 Agent；溢出输出可被模型分页读取；命令字符串安全缺口关闭。
- 成本：`TodoItem` 与 schema 变更需同步客户端生成物；后续 Wave 2/3 仍需处理多模态工具结果、`apply_patch`、ToolSearch、持久进程、重启恢复等大项。
