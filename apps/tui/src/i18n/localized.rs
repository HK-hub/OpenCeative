//! 本地化提示文本：保存文案键与延迟解析的参数，渲染时才绑定语言。
//!
//! 设计原因：提示由异步副作用层产生，而语言可在运行期通过 `/lang` 切换；
//! 若在产生时即格式化为字符串，切换语言后旧提示仍会停留在原文案。
//! 因此这里保存 `Text` 键 + 参数，绘制时按当前 locale 渲染。

use super::{Locale, Text, text};

/// 模板占位符左括号。
const PLACEHOLDER_OPEN: char = '{';
/// 模板占位符右括号。
const PLACEHOLDER_CLOSE: char = '}';

/// 文案参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arg {
    /// 字面参数（会话 ID、模型名、错误文本等不参与翻译的值）。
    Literal(String),
    /// 嵌套文案键，渲染时先按 locale 解析（例如失败上下文标签）。
    Key(Text),
    /// 嵌套的另一条本地化文本，渲染时先解析（例如状态栏分段）。
    Nested(LocalizedText),
}

impl Arg {
    /// 用字面值构造参数。
    #[must_use]
    pub fn literal(value: impl Into<String>) -> Self {
        Self::Literal(value.into())
    }

    /// 用嵌套文案键构造参数。
    #[must_use]
    pub const fn key(key: Text) -> Self {
        Self::Key(key)
    }

    /// 用嵌套本地化文本构造参数。
    #[must_use]
    pub const fn nested(text: LocalizedText) -> Self {
        Self::Nested(text)
    }

    /// 解析为字符串。
    fn resolve(&self, locale: Locale) -> String {
        match self {
            Self::Literal(value) => value.clone(),
            Self::Key(key) => text(locale, *key).to_owned(),
            Self::Nested(inner) => inner.render(locale),
        }
    }
}

/// 一条可延迟渲染的本地化文本。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalizedText {
    key: Text,
    args: Vec<Arg>,
}

impl LocalizedText {
    /// 构造无参数文本。
    #[must_use]
    pub const fn new(key: Text) -> Self {
        Self {
            key,
            args: Vec::new(),
        }
    }

    /// 构造带参数文本。
    #[must_use]
    pub fn with_args(key: Text, args: Vec<Arg>) -> Self {
        Self { key, args }
    }

    /// 构造单字面参数文本。
    #[must_use]
    pub fn with_literal(key: Text, value: impl Into<String>) -> Self {
        Self {
            key,
            args: vec![Arg::Literal(value.into())],
        }
    }

    /// 构造「操作失败：原因」文本。
    #[must_use]
    pub fn failure(context: Text, message: impl Into<String>) -> Self {
        Self {
            key: Text::FailureLine,
            args: vec![Arg::Key(context), Arg::Literal(message.into())],
        }
    }

    /// 文案键。
    #[must_use]
    pub const fn key(&self) -> Text {
        self.key
    }

    /// 按当前 locale 渲染为可显示字符串。
    #[must_use]
    pub fn render(&self, locale: Locale) -> String {
        let template = text(locale, self.key);
        if self.args.is_empty() {
            return template.to_owned();
        }
        let resolved: Vec<String> = self.args.iter().map(|arg| arg.resolve(locale)).collect();
        substitute(template, &resolved)
    }
}

impl From<Text> for LocalizedText {
    /// 由无参数文案键构造。
    fn from(key: Text) -> Self {
        Self::new(key)
    }
}

/// 把模板中的 `{索引}` 替换为对应参数，无法解析的索引保持原样。
fn substitute(template: &str, args: &[String]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find(PLACEHOLDER_OPEN) {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + PLACEHOLDER_OPEN.len_utf8()..];
        let Some(close) = after_open.find(PLACEHOLDER_CLOSE) else {
            out.push_str(&rest[open..]);
            return out;
        };
        let index_text = &after_open[..close];
        let consumed = open + PLACEHOLDER_OPEN.len_utf8() + close + PLACEHOLDER_CLOSE.len_utf8();
        match index_text
            .parse::<usize>()
            .ok()
            .and_then(|index| args.get(index))
        {
            Some(value) => out.push_str(value),
            None => out.push_str(&rest[..consumed]),
        }
        rest = &rest[consumed..];
    }
    out.push_str(rest);
    out
}
