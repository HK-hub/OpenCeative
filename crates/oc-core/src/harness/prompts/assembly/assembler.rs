//! 默认模板装配器：单遍扫描模板，按 section 内容指纹缓存结果。

use std::collections::HashMap;
use std::sync::Mutex;

use super::sections::{fingerprint, is_known_section, render};
use super::types::{
    PromptAssembler, PromptAssemblyInput, PromptAssemblyOutput, PromptSectionTrace,
};

const MAX_CACHE_ENTRIES: usize = 1_024;
const PLACEHOLDER_OPEN: &str = "{{";
const PLACEHOLDER_CLOSE: &str = "}}";

/// 默认模板装配器：按内容指纹缓存 section，变化时按需重算。
#[derive(Default)]
pub struct TemplatePromptAssembler {
    cache: Mutex<HashMap<(String, String), (u64, String)>>,
}

impl TemplatePromptAssembler {
    /// 创建空缓存装配器。
    pub fn new() -> Self {
        Self::default()
    }

    fn cached_section(
        &self,
        session_id: &str,
        name: &str,
        fingerprint: u64,
        render: impl FnOnce() -> Option<String>,
    ) -> Option<String> {
        {
            let cache = self
                .cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some((cached_fingerprint, value)) =
                cache.get(&(session_id.to_owned(), name.to_owned()))
                && *cached_fingerprint == fingerprint
            {
                return (!value.is_empty()).then(|| value.clone());
            }
        }
        let rendered = render();
        let stored = rendered.clone().unwrap_or_default();
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.len() >= MAX_CACHE_ENTRIES {
            cache.clear();
        }
        cache.insert(
            (session_id.to_owned(), name.to_owned()),
            (fingerprint, stored),
        );
        rendered.filter(|value| !value.trim().is_empty())
    }

    fn section(&self, name: &str, input: &PromptAssemblyInput) -> Option<String> {
        let fingerprint = fingerprint(name, input);
        self.cached_section(&input.session_id, name, fingerprint, || render(name, input))
    }
}

impl PromptAssembler for TemplatePromptAssembler {
    fn assemble(&self, input: &PromptAssemblyInput) -> PromptAssemblyOutput {
        let template = &input.assembly_template;
        let mut output = String::with_capacity(template.len() + 256);
        let mut traces: Vec<PromptSectionTrace> = Vec::new();
        let mut cursor = 0_usize;
        while let Some(relative_start) = template[cursor..].find(PLACEHOLDER_OPEN) {
            let start = cursor + relative_start;
            output.push_str(&template[cursor..start]);
            let after = &template[start + PLACEHOLDER_OPEN.len()..];
            let Some(relative_end) = after.find(PLACEHOLDER_CLOSE) else {
                output.push_str(&template[start..]);
                cursor = template.len();
                break;
            };
            let name_end = start + PLACEHOLDER_OPEN.len() + relative_end;
            let name = template[start + PLACEHOLDER_OPEN.len()..name_end].trim();
            let placeholder_end = name_end + PLACEHOLDER_CLOSE.len();
            if is_known_section(name) {
                let section = self.section(name, input);
                if !traces.iter().any(|trace| trace.name == name) {
                    traces.push(PromptSectionTrace {
                        name: name.to_owned(),
                        included: section.is_some(),
                        chars: section.as_ref().map_or(0, |value| value.chars().count()),
                    });
                }
                output.push_str(section.as_deref().unwrap_or(""));
            } else {
                output.push_str(&template[start..placeholder_end]);
            }
            cursor = placeholder_end;
        }
        if cursor < template.len() {
            output.push_str(&template[cursor..]);
        }
        PromptAssemblyOutput {
            system_prompt: normalize_blank_lines(output),
            sections: traces,
        }
    }
}

fn normalize_blank_lines(text: String) -> String {
    let mut output = String::with_capacity(text.len());
    let mut newlines = 0_usize;
    for character in text.chars() {
        if character == '\n' {
            newlines += 1;
            if newlines > 2 {
                continue;
            }
        } else {
            newlines = 0;
        }
        output.push(character);
    }
    output.trim().to_owned()
}
