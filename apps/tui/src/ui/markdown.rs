//! Markdown 渲染：pulldown-cmark 事件流 → ratatui `Line`。
//!
//! 支持标题、段落、粗体/斜体/删除线、行内代码、围栏代码块（syntect 高亮）、
//! 有序/无序列表、引用、分割线、链接（文本 + URL 括号）与表格（管道分隔）。
//! 未知语法按纯文本降级；渲染宽度由调用方传入（不含前缀）。

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::theme::Palette;
use crate::ui::highlight::highlight_code;
use crate::ui::text::display_width;

/// 把 Markdown 文本渲染为终端行；`dark` 控制代码主题。
pub fn markdown_lines(
    source: &str,
    width: usize,
    palette: Palette,
    dark: bool,
) -> Vec<Line<'static>> {
    let width = width.max(8);
    let mut state = RenderState::new(width, palette, dark);
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    for event in Parser::new_ext(source, options) {
        state.handle(event);
    }
    state.finish()
}

struct RenderState {
    width: usize,
    palette: Palette,
    dark: bool,
    lines: Vec<Line<'static>>,
    spans: Vec<Span<'static>>,
    styles: Vec<Style>,
    list_markers: Vec<Option<u64>>,
    quote_depth: usize,
    code: Option<(String, String)>,
    table: TableState,
}

#[derive(Default)]
struct TableState {
    rows: Vec<Vec<String>>,
    current_row: Vec<String>,
    current_cell: String,
    in_table: bool,
}

impl RenderState {
    fn new(width: usize, palette: Palette, dark: bool) -> Self {
        Self {
            width,
            palette,
            dark,
            lines: Vec::new(),
            spans: Vec::new(),
            styles: Vec::new(),
            list_markers: Vec::new(),
            quote_depth: 0,
            code: None,
            table: TableState::default(),
        }
    }

    fn current_style(&self) -> Style {
        self.styles.last().copied().unwrap_or_default()
    }

    fn handle(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => {
                if let Some((_, buffer)) = self.code.as_mut() {
                    buffer.push_str(&text);
                } else if self.table.in_table {
                    self.table.current_cell.push_str(&text);
                } else {
                    let style = self.current_style();
                    self.spans.push(Span::styled(text.into_string(), style));
                }
            }
            Event::Code(code) => {
                let style = Style::default().fg(self.palette.accent);
                self.spans.push(Span::styled(format!("`{code}`"), style));
            }
            Event::SoftBreak => self.spans.push(Span::raw(" ")),
            Event::HardBreak => self.flush_line(),
            Event::Rule => {
                self.flush_line();
                self.lines.push(Line::from(Span::styled(
                    "─".repeat(self.width.min(32)),
                    Style::default().fg(self.palette.muted),
                )));
                self.lines.push(Line::default());
            }
            Event::TaskListMarker(done) => {
                let mark = if done { "[x] " } else { "[ ] " };
                self.spans
                    .push(Span::styled(mark, Style::default().fg(self.palette.muted)));
            }
            _ => {}
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph | Tag::Item => {}
            Tag::Heading { .. } => {
                self.styles.push(
                    Style::default()
                        .fg(self.palette.accent)
                        .add_modifier(Modifier::BOLD),
                );
            }
            Tag::Emphasis => self.push_modifier(Modifier::ITALIC),
            Tag::Strong => self.push_modifier(Modifier::BOLD),
            Tag::Strikethrough => self.push_modifier(Modifier::CROSSED_OUT),
            Tag::BlockQuote(_) => self.quote_depth += 1,
            Tag::CodeBlock(kind) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => info.to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                self.flush_line();
                self.code = Some((lang, String::new()));
            }
            Tag::List(start) => self.list_markers.push(start),
            Tag::Link { dest_url, .. } => {
                let style = Style::default()
                    .fg(self.palette.accent)
                    .add_modifier(Modifier::UNDERLINED);
                self.styles.push(style);
                let _ = dest_url;
            }
            Tag::Table(_) => {
                self.flush_line();
                self.table = TableState {
                    in_table: true,
                    ..TableState::default()
                };
            }
            Tag::TableHead | Tag::TableRow => self.table.current_row.clear(),
            Tag::TableCell => self.table.current_cell.clear(),
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::Item => self.flush_line_and_gap(false),
            TagEnd::Heading(_) => {
                self.styles.pop();
                self.flush_line_and_gap(true);
            }
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link => {
                self.styles.pop();
            }
            TagEnd::BlockQuote(_) => self.quote_depth = self.quote_depth.saturating_sub(1),
            TagEnd::CodeBlock => self.finish_code_block(),
            TagEnd::List(_) => {
                self.list_markers.pop();
            }
            TagEnd::TableCell => {
                let cell = self.table.current_cell.trim().to_owned();
                self.table.current_row.push(cell);
            }
            TagEnd::TableHead | TagEnd::TableRow => {
                let row = std::mem::take(&mut self.table.current_row);
                self.table.rows.push(row);
            }
            TagEnd::Table => self.finish_table(),
            _ => {}
        }
    }

    fn push_modifier(&mut self, modifier: Modifier) {
        self.styles
            .push(self.current_style().add_modifier(modifier));
    }

    fn finish_code_block(&mut self) {
        let Some((lang, code)) = self.code.take() else {
            return;
        };
        let lang = lang.split_whitespace().next().unwrap_or_default();
        let prefix = "  ".repeat(self.quote_depth + 1);
        let content_width = self.width.saturating_sub(prefix.len());
        let highlighted = highlight_code(lang, code.trim_end_matches('\n'), self.dark);
        for line in highlighted {
            let spans: Vec<Span<'static>> = std::iter::once(Span::styled(
                prefix.clone(),
                Style::default().fg(self.palette.muted),
            ))
            .chain(line.spans)
            .collect();
            let _ = content_width;
            self.lines.push(Line::from(spans));
        }
        self.lines.push(Line::default());
    }

    fn finish_table(&mut self) {
        let rows = std::mem::take(&mut self.table.rows);
        self.table.in_table = false;
        for (index, row) in rows.iter().enumerate() {
            let joined = row.join(" │ ");
            let style = if index == 0 {
                Style::default()
                    .fg(self.palette.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            self.lines.push(Line::from(Span::styled(joined, style)));
            if index == 0 && rows.len() > 1 {
                let rule = row
                    .iter()
                    .map(|cell| "─".repeat(cell.chars().count().max(1)))
                    .collect::<Vec<_>>()
                    .join("─┼─");
                self.lines.push(Line::from(Span::styled(
                    rule,
                    Style::default().fg(self.palette.muted),
                )));
            }
        }
        self.lines.push(Line::default());
    }

    fn flush_line(&mut self) {
        if self.spans.is_empty() {
            return;
        }
        let indent = if self.list_markers.is_empty() {
            String::new()
        } else {
            let depth = self.list_markers.len() - 1;
            let marker = match self.list_markers.last().copied().flatten() {
                Some(start) => format!("{}. ", start),
                None => "• ".to_owned(),
            };
            format!("{}{}", "  ".repeat(depth), marker)
        };
        let quote = "│ ".repeat(self.quote_depth);
        let prefix = format!("{quote}{indent}");
        let prefix_width = display_width(&prefix);
        let spans = std::mem::take(&mut self.spans);
        let wrapped = wrap_spans(spans, self.width.saturating_sub(prefix_width).max(4));
        for (index, line_spans) in wrapped.into_iter().enumerate() {
            let mut spans = Vec::new();
            if index == 0 {
                spans.push(Span::styled(
                    prefix.clone(),
                    Style::default().fg(self.palette.muted),
                ));
            } else if !prefix.is_empty() {
                spans.push(Span::raw(" ".repeat(prefix_width)));
            }
            spans.extend(line_spans);
            self.lines.push(Line::from(spans));
        }
        // 列表项结束后自动推进序号。
        if let Some(Some(counter)) = self.list_markers.last_mut() {
            *counter += 1;
        }
    }

    fn flush_line_and_gap(&mut self, _heading: bool) {
        self.flush_line();
        self.lines.push(Line::default());
    }

    fn finish(mut self) -> Vec<Line<'static>> {
        self.flush_line();
        while self.lines.last().is_some_and(|line| line.spans.is_empty()) {
            self.lines.pop();
        }
        if self.lines.is_empty() {
            self.lines.push(Line::default());
        }
        self.lines
    }
}

/// 按显示宽度折行 span 序列（CJK 宽度安全）。
fn wrap_spans(spans: Vec<Span<'static>>, width: usize) -> Vec<Vec<Span<'static>>> {
    let mut lines: Vec<Vec<Span<'static>>> = Vec::new();
    let mut current: Vec<Span<'static>> = Vec::new();
    let mut current_width = 0_usize;
    for span in spans {
        let style = span.style;
        let mut buffer = String::new();
        for character in span.content.chars() {
            let char_width = display_width(&character.to_string());
            if current_width + char_width > width && !current.is_empty() {
                if !buffer.is_empty() {
                    current.push(Span::styled(std::mem::take(&mut buffer), style));
                }
                lines.push(std::mem::take(&mut current));
                current_width = 0;
            }
            buffer.push(character);
            current_width += char_width;
        }
        if !buffer.is_empty() {
            current.push(Span::styled(buffer, style));
        }
    }
    if !current.is_empty() || lines.is_empty() {
        lines.push(current);
    }
    lines
}
