use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::tui::theme;

pub fn render_markdown(input: &str) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut in_code_block = false;

    for raw in input.lines() {
        let trimmed = raw.trim_start();
        if let Some(rest) = trimmed.strip_prefix("```") {
            if !in_code_block {
                in_code_block = true;
                let lang = rest.trim();
                let header = if lang.is_empty() {
                    "┌─ code".to_string()
                } else {
                    format!("┌─ {lang}")
                };
                lines.push(Line::from(Span::styled(
                    header,
                    Style::default().fg(theme::FG_MUTED),
                )));
            } else {
                in_code_block = false;
                lines.push(Line::from(Span::styled(
                    "└─",
                    Style::default().fg(theme::FG_MUTED),
                )));
            }
            continue;
        }

        if in_code_block {
            lines.push(Line::from(vec![
                Span::styled("│ ", Style::default().fg(theme::FG_MUTED)),
                Span::styled(
                    raw.to_string(),
                    Style::default()
                        .fg(theme::ACCENT_CYAN)
                        .bg(theme::BG_SURFACE),
                ),
            ]));
            continue;
        }

        if let Some(h) = trimmed.strip_prefix("### ") {
            lines.push(Line::from(Span::styled(
                h.to_string(),
                Style::default()
                    .fg(theme::ACCENT_VIOLET)
                    .add_modifier(Modifier::BOLD),
            )));
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("## ") {
            lines.push(Line::from(Span::styled(
                h.to_string(),
                Style::default()
                    .fg(theme::ACCENT_CYAN)
                    .add_modifier(Modifier::BOLD),
            )));
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("# ") {
            lines.push(Line::from(Span::styled(
                h.to_string(),
                Style::default()
                    .fg(theme::ACCENT_CYAN)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            )));
            continue;
        }

        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            let indent_len = raw.len().saturating_sub(trimmed.len());
            let mut spans = vec![
                Span::raw(" ".repeat(indent_len)),
                Span::styled("• ", Style::default().fg(theme::ACCENT_CYAN)),
            ];
            spans.extend(parse_inline(item));
            lines.push(Line::from(spans));
            continue;
        }

        lines.push(Line::from(parse_inline(raw)));
    }

    lines
}

fn parse_inline(text: &str) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut buf = String::new();

    while i < chars.len() {
        if chars[i] == '`' {
            if !buf.is_empty() {
                spans.push(Span::styled(
                    std::mem::take(&mut buf),
                    Style::default().fg(theme::FG_PRIMARY),
                ));
            }
            i += 1;
            let mut code = String::new();
            while i < chars.len() && chars[i] != '`' {
                code.push(chars[i]);
                i += 1;
            }
            if i < chars.len() && chars[i] == '`' {
                i += 1;
            }
            spans.push(Span::styled(
                format!(" {code} "),
                Style::default()
                    .fg(theme::ACCENT_AMBER)
                    .bg(theme::BG_HIGHLIGHT),
            ));
            continue;
        }

        if i + 1 < chars.len() && chars[i] == '*' && chars[i + 1] == '*' {
            if !buf.is_empty() {
                spans.push(Span::styled(
                    std::mem::take(&mut buf),
                    Style::default().fg(theme::FG_PRIMARY),
                ));
            }
            i += 2;
            let mut bold = String::new();
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '*') {
                bold.push(chars[i]);
                i += 1;
            }
            if i + 1 < chars.len() && chars[i] == '*' && chars[i + 1] == '*' {
                i += 2;
            }
            spans.push(Span::styled(
                bold,
                Style::default()
                    .fg(theme::FG_PRIMARY)
                    .add_modifier(Modifier::BOLD),
            ));
            continue;
        }

        buf.push(chars[i]);
        i += 1;
    }

    if !buf.is_empty() {
        spans.push(Span::styled(buf, Style::default().fg(theme::FG_PRIMARY)));
    }

    if spans.is_empty() {
        spans.push(Span::raw(""));
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_headings_code_and_inline_styles() {
        let md = "# Title\nUse `cargo test` and **verify**.\n```rust\nfn main() {}\n```\n- item 1";
        let rendered = render_markdown(md);
        assert!(rendered.len() >= 6);
    }
}
