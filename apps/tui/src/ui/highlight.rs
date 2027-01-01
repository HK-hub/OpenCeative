//! 代码块语法高亮（syntect + 内置语法/主题，结果进 LRU 缓存）。

use std::num::NonZeroUsize;
use std::sync::{Mutex, OnceLock};

use lru::LruCache;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use syntect::easy::HighlightLines;
use syntect::highlighting::{Theme, ThemeSet};
use syntect::parsing::SyntaxSet;
use syntect::util::LinesWithEndings;

/// 高亮缓存容量（代码块数量）。
const HIGHLIGHT_CACHE_CAPACITY: usize = 64;
/// 深色代码主题名。
const THEME_DARK: &str = "base16-ocean.dark";
/// 浅色代码主题名。
const THEME_LIGHT: &str = "InspiredGitHub";

fn syntax_set() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

fn theme_set() -> &'static ThemeSet {
    static SET: OnceLock<ThemeSet> = OnceLock::new();
    SET.get_or_init(ThemeSet::load_defaults)
}

fn theme_for(dark: bool) -> &'static Theme {
    let set = theme_set();
    let name = if dark { THEME_DARK } else { THEME_LIGHT };
    set.themes
        .get(name)
        .or_else(|| set.themes.values().next())
        .expect("syntect 默认主题集非空")
}

/// 高亮缓存键：(语言, 代码, 是否深色)。
type HighlightKey = (String, String, bool);
/// 高亮缓存类型。
type HighlightCache = LruCache<HighlightKey, Vec<Line<'static>>>;

fn cache() -> &'static Mutex<HighlightCache> {
    static CACHE: OnceLock<Mutex<HighlightCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(LruCache::new(
            NonZeroUsize::new(HIGHLIGHT_CACHE_CAPACITY).expect("容量非零"),
        ))
    })
}

/// 高亮代码块；未知语言降级为纯文本（保持缩进）。
pub fn highlight_code(lang: &str, code: &str, dark: bool) -> Vec<Line<'static>> {
    let key = (lang.to_ascii_lowercase(), code.to_owned(), dark);
    if let Ok(mut guard) = cache().lock()
        && let Some(hit) = guard.get(&key)
    {
        return hit.clone();
    }
    let lines = render_highlight(lang, code, dark);
    if let Ok(mut guard) = cache().lock() {
        guard.put(key, lines.clone());
    }
    lines
}

fn render_highlight(lang: &str, code: &str, dark: bool) -> Vec<Line<'static>> {
    let set = syntax_set();
    let Some(syntax) = set.find_syntax_by_token(lang) else {
        return plain_lines(code);
    };
    let mut highlighter = HighlightLines::new(syntax, theme_for(dark));
    let mut lines = Vec::new();
    for line in LinesWithEndings::from(code) {
        let Ok(ranges) = highlighter.highlight_line(line, set) else {
            return plain_lines(code);
        };
        let mut spans = Vec::new();
        for (style, text) in ranges {
            let text = text.trim_end_matches(['\r', '\n']);
            if text.is_empty() {
                continue;
            }
            spans.push(Span::styled(
                text.to_owned(),
                Style::default().fg(Color::Rgb(
                    style.foreground.r,
                    style.foreground.g,
                    style.foreground.b,
                )),
            ));
        }
        lines.push(Line::from(spans));
    }
    if lines.is_empty() {
        lines.push(Line::default());
    }
    lines
}

fn plain_lines(code: &str) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = code
        .lines()
        .map(|line| Line::from(Span::raw(line.to_owned())))
        .collect();
    if lines.is_empty() {
        lines.push(Line::default());
    }
    lines
}
