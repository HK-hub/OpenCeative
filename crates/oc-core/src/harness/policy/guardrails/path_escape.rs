//! 路径越界护栏：拒绝 `..` 逃逸与工作区外绝对路径。

use std::path::{Component, Path};

use serde_json::Value;

use super::super::ports::Guardrail;
use super::super::types::{PolicyDecision, PolicyInput};

const PATH_ARGUMENT: &str = "path";

/// 路径越界护栏：拒绝 `..` 逃逸与绝对路径越出工作区。
#[derive(Debug, Default, Clone, Copy)]
pub struct PathEscapeGuardrail;

impl Guardrail for PathEscapeGuardrail {
    fn name(&self) -> &'static str {
        "path_escape"
    }

    fn check(&self, input: &PolicyInput) -> Option<PolicyDecision> {
        let raw = input.arguments.get(PATH_ARGUMENT).and_then(Value::as_str)?;
        let path = Path::new(raw);
        if path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
        {
            return Some(PolicyDecision::deny("路径包含 .. 越界组件，已由护栏拒绝"));
        }
        if path.is_absolute() && !path.starts_with(&input.cwd) {
            return Some(PolicyDecision::deny("绝对路径超出会话工作区，已由护栏拒绝"));
        }
        None
    }
}
