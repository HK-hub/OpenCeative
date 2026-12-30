# ADR-0031：Harness 运行时差距补齐（Wave 4）

- 状态：已接受（2026-12-30，方案 A）
- 日期：2026-12-30
- 决策者：OpenCreative 团队
- 调研：`docs/research/20261230-harness-runtime-gap-wave.md`
- 设计：`docs/design/harness/22-Harness运行时差距补齐.md`

## 背景

逐模块审计 Harness 运行时并对比 Claude Code、Codex、OpenCode、Grok Build、Qwen Code、OpenClaw 等实现后，确认 4 个真实差距/缺陷：工具白名单与配置禁用未在调用期统一拒绝（越权时整轮失败、`question.enabled=false` 可被绕过）、空响应恢复策略已实现但未接入 `model_step`（死代码）、缺少用户级全局指令加载、嵌套配置段 overlay 粒度粗导致基线自定义子字段被覆盖。用户要求继续深入优化所有 Harness 模块并补齐差距。

## 决策

1. **G1 工具调用期统一拒绝**：`DefaultToolExecutor::prepare_call` 在 schema 校验前执行配置守卫（`question.enabled=false`、`goal.enabled=false`、子代理目标工具）与 `allowed_tools` 校验，拒绝返回 `ToolOutput::error` + `PolicyDecision::deny` + `ToolCallCompleted(status=tool_not_allowed|tool_disabled)`；`model_step` 移除硬失败 `HarnessError::ToolNotAllowed`（删除该变体）；`assembly/tools.rs` 按 `question.enabled` 条件注入依赖。
2. **G2 空响应恢复接线**：`model_step` 对“无 tool_calls 且文本 trim 为空”的响应调用 `decide_recovery(FailureKind::EmptyResponse)` 并执行 `apply_model_recovery`（追加 `EMPTY_RESPONSE_PROMPT` 并重试一次）；不可恢复时返回 `EmptyModelResponse`。
3. **G3 用户级全局指令**：`FileProjectInstructionsLoader` 默认加载 `<home>/.opencreative/{AGENTS.override.md,AGENTS.md,CLAUDE.md}`，先于工作区祖先链、去重、纳入 64KiB/文件与 128KiB/总量预算及缓存指纹；新增 `with_user_dir(Option<PathBuf>)`；更新渲染头部说明。
4. **G4 按字段深度 overlay**：`session_scope::overlay_explicit` 改为基于 `serde_json` 的默认值差分深度合并（对象/映射按 key 递归，数组/标量整体替换），返回 `Result<(), HarnessError>` 并由 `ConfigScopeResolver` 传播。
5. **G5 权限策略作用域**：`PolicyInput` 增加可选 `settings: Option<Arc<HarnessSettings>>` 与 `with_settings`；`DefaultToolExecutor::evaluate_policy` 注入 `request.settings`；`PermissionPolicyEvaluator` 优先按 `input.settings` 评估 `permission.mode/rules`（缺省回退全局快照）。
6. **G6 结果治理作用域**：`ToolResultPolicy` 增加默认方法 `apply_with_limit(..., max_chars)`（默认转发 `apply`）；`DefaultToolResultPolicy` 覆写使用传入上限；`execute.rs` 传入 `request.settings.max_tool_output_chars`。
7. 不新增第三方依赖；不修改协议、数据库表、配置种子与 `PROTOCOL_VERSION`（保持 `0.1.0`）。

## 不变式与后果

- 工具越权/禁用不再终止整轮 turn，模型收到明确错误结果后可恢复；拒绝路径不进入审批与执行环境，无副作用；`allowed_tools=None` 仍表示不限制。
- 空响应仅重试一次（受 `recovery.enabled` 与 `max_model_calls` 预算约束），第二次失败保持稳定错误码 `empty_model_response`。
- 指令顺序固定为：用户全局（`~/.opencreative`）→ 项目根到工作区祖先链（每目录 `AGENTS.override.md > AGENTS.md > CLAUDE.md`）；单文件/总量预算与既有策略一致；本地测试通过 `with_user_dir(None)` 隔离真实 home。
- overlay 仅覆盖显式偏离默认值的叶子字段；基线设置中未被配置中心覆盖的子字段保持不变；序列化/反序列化错误显式失败。
- 权限策略与结果治理使用同一 turn 会话作用域快照，项目/会话级 `permission.mode`、`permission.rules` 与 `tools.max_tool_output_chars` 覆盖生效；`PolicyInput::new` 默认 `settings=None` 的既有调用保持全局快照行为。
- 已同步 `docs/design/harness/README.md`、`docs/adr/README.md` 与 `docs/standards/agent-verified-components.md`。
