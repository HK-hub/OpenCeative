# ADR-0037：子代理模型解析与显式模型锁定

- 状态：已接受（2026-12-30，已实施）
- 日期：2026-12-30
- 决策者：OpenCreative 团队
- 调研：`docs/research/20261230-subagent-model-inheritance.md`
- 设计：`docs/design/harness/28-子代理模型继承与显式模型锁定.md`

## 背景

现有子代理只在 `SubagentRequest.model`/`SubagentProfile.model` 有值时覆盖 `default_model`，否则落到子会话作用域或全局默认模型，并未继承 main agent 当前生效模型。显式配置模型的子代理仍受全局 `recovery.fallback_models` 和 Skill `model` 覆盖影响，可能在失败时自动切换模型，违反用户对成本、模型身份与可预期性的控制。

## 备选方案

1. 方案 A：类型化 `SubagentModelResolver` + `ModelExecutionPolicy`；显式模型锁定，禁止跨模型 fallback 与 Skill 模型覆盖；继承路径保持普通策略；错误回传 main agent。
2. 方案 B：仅对显式子代理清空 `recovery.fallback_models`；实现小，但 Skill 仍可覆盖显式模型，缺少来源审计。
3. 方案 C：显式模型禁用所有恢复动作（含同模型瞬态重试与压缩）；最严格但降低可用性，超出用户“不要自动切换模型”的要求。

## 决策

1. 采用**方案 A**。模型优先级固定为：工具请求显式模型 > 子代理画像显式模型 > 父会话当前生效模型。
2. 父会话当前模型由 `ToolStep` 的 `LoopState::effective_model()` 注入 `ToolContext.current_model`，再传给 `SubagentRequest.parent_model`；缺失时回退父会话作用域的 `default_model`；仍不可解析则 fail closed，不静默使用全局默认。
3. 显式模型（`Request`/`Profile`）生成 `ModelExecutionPolicy { allow_model_fallback: false, allow_skill_model_override: false }`，并沿着未配置模型的嵌套子代理继承父锁定策略。
4. `DefaultRecoveryPolicy` 读取 `RecoveryInput.allow_model_fallback`；为 false 时不产生 `SwitchModel`，但保留同模型瞬态重试、压缩、输出续写与空响应纠正。
5. 模型不可用、无额度、鉴权、非法请求、过载耗尽等错误以稳定失败码回传父代理；不自动换模型、不自动探测配额；错误与日志不含 Request Header、密钥或原始 Provider 响应体。
6. `SubagentStarted` 事件记录 `model`/`model_source`/`parent_model`；不新增配置种子（复用 `recovery.fallback_models`，显式路径硬忽略）。

## 后果

- 满足“未配置则继承父当前模型、配置则锁定并回传错误”的产品语义；模型选择可审计、可测试。
- `ToolContext`/`ToolExecutionRequest`/`LoopRequest`/`LoopState`/`RecoveryInput` 需要贯通模型策略；修改 `effective_model` 必须回归主循环、Skill、fallback、压缩与子代理。
- 显式模型无法利用跨模型 fallback 提高成功率；这是用户明确选择的确定性代价。
- 不引入新依赖、表结构或兼容别名；`oc-agent` 仍保持纯状态机。

## 验证

- 单元/集成测试覆盖优先级、父模型继承、父后续切模型不影响已创建子代理、嵌套继承与锁定传递、显式模型下无 `SwitchModel`/fallback 请求、Skill 覆盖被忽略、错误脱敏与事件字段。
- 运行全量 fmt/clippy/Test/doc/schema 门禁。
