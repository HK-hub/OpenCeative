# 18 工具能力对齐与安全加固（Wave 1）

- 状态：已实施（2026-12-30）
- 关联：`docs/research/20261230-harness-deep-gap-audit.md`、`docs/adr/0027-harness-tool-parity-wave1.md`
- 范围：`oc-core` 工具层、搜索后端、结果治理、策略护栏、Web 抓取、Todo 协议/持久化、子代理与 Skill 工具参数。

## 1. 目标

按主流 Agent（Claude Code / OpenClaude / OpenCode / Codex）对照结果，补齐工具层高频能力与失败语义，并修复结果溢出无法读取的闭环缺口与危险 shell 命令护栏盲区。

## 2. 工具能力矩阵（本批）

| 工具 | 新增/对齐能力 | 与参考 Agent 对应 |
|---|---|---|
| `grep` | `before_context`/`after_context`、`line_numbers`、`offset`、`head_limit`（默认 250，0=上限内尽量多）、多 glob（逗号/空格，保留 `{a,b}`）、dot-all multiline、VCS 目录排除、确定性分页 | OpenClaude GrepTool `-A/-B/-C/-n/head_limit/offset/multiline` |
| `glob` | `limit` 参数，受 `max_list_entries` 安全上限约束 | OpenCode GlobTool `limit` |
| `read_file` | NUL 字节二进制检测并拒绝（`ToolError::BinaryFile`） | OpenCode/OpenClaude 二进制拒绝语义 |
| `edit_file` | 拒绝无变化编辑；精确匹配失败时自动适配 CRLF/LF 并保留文件换行 | OpenCode EditTool 换行保留 |
| `write_file` | 原子写入（临时文件 + rename）；输出新建/覆盖状态 | Claude Code Write 反馈语义 |
| `run_command` | `timeout_ms` 单次覆盖（1..=600000） | OpenCode Shell 超时覆盖 |
| `load_skill` | 可选 `args` 透传并附在技能输出中 | OpenClaude SkillTool `args` |
| `subagent` | 可选 `model` 覆盖，校验后写入 profile 模型 | Claude Code Agent 模型参数 |
| `todo_write` | `TodoItem.active_form` 可选字段（协议/DB/渲染/校验） | Claude Code TodoWrite `activeForm` |
| `read_spill`（新增） | 按 `spill:<id>` 分页读取溢出内容，返回字符范围与下一页 offset | 补齐本项目 SpillRepository 闭环（对应 Claude Code/OpenCode 提供完整输出路径） |

## 3. 结果治理与溢出读取

- 触发器：`DefaultToolResultPolicy` 仍按 `max_tool_output_chars` 截断；超过上限写入 `SpillRepository` 并追加 `spill:<id>` 与 `read_spill` 指引。
- 读取：`read_spill` 输入 `id`/`offset`/`limit`；默认单页大小按 `max_tool_output_chars - 200` 预留头部，保证结果不会再次触发溢出；输出 `溢出内容 id=...`、`字符范围：start..end / total（下一页 offset=end）` 与正文。
- 安全：只读工具、默认策略放行、不访问工作区外路径；未知 id 返回工具级错误。

## 4. 命令护栏

- 处理面：`run_command` 的结构化 `program/args` 与 shell `command` 字符串。
- 解析：按 `; & | ( ) 反引号 换行` 分段，段内空白分词并剥离引号；跳过 `NAME=value` 与 `sudo/doas/nohup/time/command/exec` 包装。
- 规则：高破坏性程序（`format/mkfs/shutdown/reboot/poweroff/halt/diskpart/fdisk/parted`、`mkfs.*`）、`rm` 递归+强制+根目录/家目录、Windows `del/erase /s`、`rd/rmdir /s`、PowerShell `Remove-Item -Recurse`、`dd of=/dev/*`、`--no-preserve-root`、嵌套 `cmd /c`/`powershell -Command`/`bash -c` 递归检查。
- 兼容：正常命令如 `git log --format=oneline -n 5` 不命中命令位程序列表，不误杀。

## 5. WebFetch 缓存

- 15 分钟 TTL、64 项 LRU；键 = `url + max_bytes + max_chars + max_redirects`；仅缓存 HTTP <400 响应；不改变 SSRF/重定向/预算校验顺序。

## 6. 验收

- `tests/tool_parity.rs` 覆盖本批参数与失败路径；`tests/policy.rs` 覆盖 shell 危险命令与安全命令；`tests/web_tools.rs` 覆盖缓存命中；`tests/subagent.rs` 覆盖模型覆盖；`tests/skills.rs`/`todo_persistence.rs` 覆盖 args 与 active_form。
- `cargo xtask schema` 同步 `TodoItem.active_form` 与 `tools::READ_SPILL`；`cargo xtask check` 全量通过。
- 未决 Wave 2/3 清单见调研文档 §9.2。
