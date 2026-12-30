# 调研与决策：子目录指令按需动态加载

- 日期：2026-12-30
- 关联设计：`docs/design/harness/26-子目录指令按需加载.md`
- 关联 ADR：`docs/adr/0035-nested-instructions.md`
- 关联规则：`AGENTS.md` 第 9、10 节、`docs/rules/reference-research.md`
- 用户要求：继续剩余清单（子目录指令按需动态加载）。

## 1. 问题与约束

- 现状：`FileProjectInstructionsLoader` 只从工作区向上扫描祖先目录（根→工作区）与用户全局 `~/.opencreative`，不加载工作区内部子目录（如 `src/AGENTS.md`）。Claude Code 在访问子目录文件时会加载该目录的 `CLAUDE.md`/`AGENTS.md`；Codex 按项目根→cwd 合并；OpenCode 对目录指令做会话级扫描。
- 目标：当工具调用访问工作区内子目录文件时，动态记录其目录链，并在后续模型步的 `ProjectInstructions` 中追加这些子目录的指令文件（`AGENTS.override.md > AGENTS.md > CLAUDE.md`），不改磁盘、不越过工作区、不影响压缩（指令每模型步重算）；去重、排序确定、受限数量。
- 约束：不新增依赖/配置/协议；`ProjectInstructionsLoader` 增加默认方法保持兼容；工具参数解析在 `spawn_blocking` 中做只读 canonicalize（不阻塞 Tokio）；单个 turn 最多跟踪 16 个目录；只接受 canonical 路径位于工作区内的目录。

## 2. 本地参考 Agent 全量调研（快照 2026-12-30）

| 项目 | 提交号 | 相关性 | 证据/检查 | 采用与否 |
|---|---|---|---|---|
| claude-code | `ff48a07` | 高 | `CHANGELOG.md:573`（子代理继承当前目录 `CLAUDE.md`/`AGENTS.md`）、`:705`（`~/.claude/CLAUDE.md`）、多处 CLAUDE.md 子目录/规则修复 | **采用**：访问子目录时按目录链加载嵌套指令；不采用：`CLAUDE_CONFIG_DIR` 专有语义 |
| codex | `c38deaa` | 中 | `codex-rs/core/src/agents_md.rs`（项目根→cwd 的 AGENTS.md 合并、user-level） | 采用：祖先链优先级；嵌套按需为本项目扩展 |
| opencode | `b12e47f1` | 中 | `packages/core/src/config/plugin/instruction.ts`、`session/instructions.ts`（全局 AGENTS.md、会话级指令加载） | 采用：目录指令分层/重扫思想；不采用：watcher 常驻 |
| qwen-code / openclaude / grok-build / deepseek-harness / minimax-code / rig / pi / crush / cline / gemini-cli / aider / goose / openhands / system-prompts-leaks | 见快照 | 低 | 各仓检索 `CLAUDE.md`/`AGENTS.md`/instructions | 无直接可复用实现或仅提示词语料；已检查排除 |

## 3. 网络检索记录（2026-12-30）

| 来源 | 结论 |
|---|---|
| `docs/research/20261230-harness-runtime-gap-wave.md`（本地调研记录） | 已核实 Claude Code `~/.claude/CLAUDE.md` 与 Codex `agents_md.rs` 层级指令证据 |
| `https://code.claude.com/docs/en/memory`、`https://developers.openai.com/codex/guides/agents-md` | 本轮抓取 TLS 失败（与前序一致）；以上述本地源码/变更记录为准 |
| `https://arxiv.org/abs/2309.02427`（CoALA，HTTP 200） | 工作记忆按需组装；嵌套指令作为按路径召回的上下文 |
| `https://arxiv.org/abs/2210.03629`（ReAct，HTTP 200） | 工具访问路径是观察，观察结果决定后续上下文 |

## 4. 外部 Agent 框架对比

rig-core/AgentScope/LangGraph 等无统一嵌套指令协议；均通过 prompt 组装阶段按作用域拼接上下文。本项目保持 `ContextFragmentProvider`/`ProjectInstructions` 端口不变，在加载器与 driver 侧扩展。

## 5. 理论基础与标准映射

| 来源 | 结论 | 落地 |
|---|---|---|
| ReAct | 工具调用路径作为观察 | `tool_step` 从成功/失败的工具参数提取 `path/from/to` 目录提示 |
| CoALA | 工作记忆按需装配 | 每模型步重新调用 `load_with_dirs`，新增子目录指令仅在访问后进入系统上下文 |

## 6. 候选组件成熟度矩阵

无新增依赖：复用 `std::fs::canonicalize`、`BTreeSet`、`tokio::task::spawn_blocking`、现有指令加载缓存与预算。

## 7. 方案对比与推荐

1. **方案 A（推荐）**：`LoopState.instruction_dirs` 记录工具路径参数命中的工作区内目录链；`ProjectInstructionsLoader::load_with_dirs` 默认兼容，`FileProjectInstructionsLoader` 追加排序去重的子目录指令文件并纳入缓存指纹；`recall_instructions` 传入目录集合。
2. **方案 B**：每轮预扫描工作区全部 `AGENTS.md`/`CLAUDE.md`。实现简单但会把无关子目录指令塞入上下文、浪费 token，且与 Claude Code 按需语义不符。
3. **方案 C**：工具实现内直接把子目录指令拼到工具结果。污染工具输出、与提示词分层冲突，拒绝。

## 8. 用户确认

Default 模式下选项式提问不可用（历史已记录）；用户明确要求继续剩余清单，按规则采用方案 A。

## 9. 实现边界与风险

- 路径提取仅解析 JSON 对象字符串字段 `path/from/to`；canonicalize 后必须 `starts_with(workspace)` 且为目录；不存在路径上溯至最近存在目录；单 turn 最多 16 个目录。
- 去重：相同 canonical 文件只加载一次（与全局/祖先链集合合并）；`append_nested_instruction_files` 排序目录保证确定性。
- 预算：嵌套文件与项目文件共享 64KiB/文件、128KiB/总量与 UTF-8 安全截断。
- 风险：工具参数异常不影响 turn（解析失败静默跳过）；每个工具结果后一次 `spawn_blocking` 小 IO；未访问的子目录不注入。

## 10. 验收

- `tests/project_instructions.rs::nested_subdirectory_instructions_are_loaded_on_demand`：访问 `src/lib.rs` 前系统提示不含嵌套指令，工具结果后的下一模型步系统提示包含 `src/AGENTS.md` 内容与路径。
- 全量门禁：fmt、schema --check、clippy、doc、workspace 测试（排除既有 `oc-sandbox-native`）。
