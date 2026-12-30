# ADR-0035：子目录指令按需动态加载

- 状态：已接受（2026-12-30）
- 调研：`docs/research/20261230-nested-instructions.md`
- 设计：`docs/design/harness/26-子目录指令按需加载.md`

## 决策

1. `ProjectInstructionsLoader` 新增默认方法 `load_with_dirs(workspace, extra_dirs)`；`FileProjectInstructionsLoader` 在基础指令（用户全局 + 祖先链）之后追加排序去重的子目录指令文件，共享既有预算与缓存指纹。
2. `driver/tool_step` 在工具执行后通过 `instruction_hints`（`spawn_blocking`）解析参数 `path/from/to`，把工作区内目录链记录到 `LoopState.instruction_dirs`（turn 内有效、上限 16）；`recall_instructions` 每模型步传入该集合。
3. 不新增依赖、配置种子、协议或持久化变更。

## 不变式与后果

- 未访问的子目录指令不会进入上下文；访问后仅追加一次（canonical 路径去重）；子目录指令与全局/祖先指令渲染顺序固定（全局→祖先根→工作区→子目录按字典序）。
- 仅工作区内 canonical 目录可被记录；路径解析失败/越界静默忽略，不影响 turn。
- 指令每模型步重新加载，压缩后自动恢复；turn 结束释放记录。
- 已同步 `docs/design/harness/README.md`、`docs/adr/README.md` 与 `docs/standards/agent-verified-components.md`。
