//! Hook 结果模型：判定、附加上下文、输入/输出改写与多监听器确定性合并。

use serde_json::Value;

/// 监听器对事件的判定。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum HookVerdict {
    /// 放行，不改变默认流程。
    #[default]
    Continue,
    /// 显式允许（`PreToolUse`/`PermissionRequest` 可据此跳过人工审批）。
    Allow,
    /// 阻断，附带原因。
    Block {
        /// 阻断原因。
        reason: String,
    },
}

/// 单个监听器或聚合后的 Hook 结果。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HookOutcome {
    verdict: HookVerdict,
    additional_context: Vec<String>,
    updated_input: Option<Value>,
    updated_output: Option<String>,
}

impl HookOutcome {
    /// 放行。
    pub fn continue_() -> Self {
        Self::default()
    }

    /// 显式允许。
    pub fn allow() -> Self {
        Self {
            verdict: HookVerdict::Allow,
            ..Self::default()
        }
    }

    /// 阻断并附带原因。
    pub fn block(reason: impl Into<String>) -> Self {
        Self {
            verdict: HookVerdict::Block {
                reason: reason.into(),
            },
            ..Self::default()
        }
    }

    /// 追加附加上下文；空白文本会被忽略。
    pub fn with_context(mut self, context: impl Into<String>) -> Self {
        let text = context.into();
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            self.additional_context.push(trimmed.to_owned());
        }
        self
    }

    /// 覆盖工具调用参数（仅 `PreToolUse` 生效）。
    pub fn with_updated_input(mut self, input: Value) -> Self {
        self.updated_input = Some(input);
        self
    }

    /// 覆盖工具输出（仅 `PostToolUse` 生效）。
    pub fn with_updated_output(mut self, output: impl Into<String>) -> Self {
        self.updated_output = Some(output.into());
        self
    }

    /// 改为显式允许。
    pub fn with_allow(mut self) -> Self {
        self.verdict = HookVerdict::Allow;
        self
    }

    /// 判定。
    pub fn verdict(&self) -> &HookVerdict {
        &self.verdict
    }

    /// 是否阻断。
    pub fn is_blocked(&self) -> bool {
        matches!(self.verdict, HookVerdict::Block { .. })
    }

    /// 是否未阻断（允许或继续）。
    pub fn is_continue(&self) -> bool {
        !self.is_blocked()
    }

    /// 是否显式允许。
    pub fn is_allowed(&self) -> bool {
        matches!(self.verdict, HookVerdict::Allow)
    }

    /// 阻断原因（仅阻断时有值）。
    pub fn block_reason(&self) -> Option<&str> {
        match &self.verdict {
            HookVerdict::Block { reason } => Some(reason),
            HookVerdict::Continue | HookVerdict::Allow => None,
        }
    }

    /// 附加上下文列表。
    pub fn additional_context(&self) -> &[String] {
        &self.additional_context
    }

    /// 合并后的附加上下文文本（空表示无）。
    pub fn context_text(&self) -> Option<String> {
        (!self.additional_context.is_empty()).then(|| self.additional_context.join("\n\n"))
    }

    /// 改写后的工具输入。
    pub fn updated_input(&self) -> Option<&Value> {
        self.updated_input.as_ref()
    }

    /// 改写后的工具输出。
    pub fn updated_output(&self) -> Option<&str> {
        self.updated_output.as_deref()
    }

    /// 将每条附加上下文截断到字符上限（追加截断标记）。
    pub(crate) fn truncate_contexts(&mut self, max_chars: usize) {
        for context in &mut self.additional_context {
            if context.chars().count() <= max_chars {
                continue;
            }
            let mut truncated: String = context.chars().take(max_chars).collect();
            truncated.push_str("...[Hook 上下文已截断]");
            *context = truncated;
        }
    }
}

/// 带来源名的单个 Hook 结果。
#[derive(Debug, Clone, PartialEq)]
pub struct NamedHookOutcome {
    /// 监听器或命令 Hook 标识。
    pub name: String,
    /// 结果。
    pub outcome: HookOutcome,
}

/// 按注册顺序合并多个结果：首个 `Block` 生效；`Allow` 次之；附加上下文按
/// 来源前缀 `[name]` 合并；`updated_input`/`updated_output` 取最后一个非空值
/// （与 Claude Code 并行 Hook 的替换语义一致）。
pub fn merge_outcomes(items: Vec<NamedHookOutcome>) -> HookOutcome {
    let mut contexts = Vec::new();
    let mut updated_input = None;
    let mut updated_output = None;
    let mut allow = false;
    let mut block: Option<String> = None;
    for NamedHookOutcome { name, outcome } in items {
        for context in outcome.additional_context {
            let trimmed = context.trim();
            if !trimmed.is_empty() {
                contexts.push(format!("[{name}]\n{trimmed}"));
            }
        }
        if let Some(input) = outcome.updated_input {
            updated_input = Some(input);
        }
        if let Some(output) = outcome.updated_output {
            updated_output = Some(output);
        }
        match outcome.verdict {
            HookVerdict::Block { reason } if block.is_none() => {
                block = Some(format!("[{name}] {reason}"));
            }
            HookVerdict::Allow => allow = true,
            HookVerdict::Block { .. } | HookVerdict::Continue => {}
        }
    }
    let verdict = if let Some(reason) = block {
        HookVerdict::Block { reason }
    } else if allow {
        HookVerdict::Allow
    } else {
        HookVerdict::Continue
    };
    HookOutcome {
        verdict,
        additional_context: contexts,
        updated_input,
        updated_output,
    }
}
