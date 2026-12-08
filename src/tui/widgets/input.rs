use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, List, ListItem, Paragraph};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::tui::app::{App, FocusPane};
use crate::tui::theme;

pub struct DraftLayout<'a> {
    pub rows: Vec<&'a str>,
    cursor: (usize, usize),
}

impl<'a> DraftLayout<'a> {
    pub fn new(text: &'a str, cursor: usize, width: u16) -> Self {
        let width = usize::from(width.max(1));
        let mut rows = Vec::new();
        let (mut start, mut col) = (0, 0);
        let mut position = (0, 0);
        for (idx, glyph) in text.grapheme_indices(true) {
            let cells = glyph.width();
            if glyph != "\n" && col > 0 && col + cells > width {
                rows.push(&text[start..idx]);
                start = idx;
                col = 0;
            }
            if (idx..idx + glyph.len()).contains(&cursor) {
                position = (rows.len(), col.min(width - 1));
            }
            if glyph == "\n" {
                rows.push(&text[start..idx]);
                start = idx + 1;
                col = 0;
            } else {
                col += cells;
            }
        }
        rows.push(&text[start..]);
        if cursor == text.len() {
            if col >= width {
                rows.push("");
                col = 0;
            }
            position = (rows.len() - 1, col);
        }
        Self {
            rows,
            cursor: position,
        }
    }
}

pub fn render(frame: &mut Frame, area: Rect, app: &App, draft: DraftLayout<'_>) {
    let focused = app.focus == FocusPane::Input && app.overlay.is_none();
    let tab = app.active_tab_ref();
    let agent_col = theme::agent_color(&tab.session.agent_id);

    let mut title_spans = vec![
        Span::raw(" "),
        Span::styled(
            tab.session.agent_id.clone(),
            Style::default().fg(agent_col).add_modifier(Modifier::BOLD),
        ),
    ];
    if let Some(model) = tab.session.display_model() {
        title_spans.push(Span::styled(" · ", theme::muted_style()));
        title_spans.push(Span::styled(
            model,
            Style::default()
                .fg(theme::FG_PRIMARY)
                .add_modifier(Modifier::BOLD),
        ));
    }
    title_spans.push(Span::styled(
        "   Enter send · Alt+Enter newline ",
        theme::muted_style(),
    ));

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(if focused {
            Style::default().fg(agent_col)
        } else {
            theme::border_style(false)
        })
        .title(Line::from(title_spans))
        .style(Style::default().bg(theme::BG_PANEL));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.is_empty() {
        return;
    }
    let (row, col) = draft.cursor;
    let first = (row + 1).saturating_sub(usize::from(inner.height));
    if app.input.is_empty() {
        frame.render_widget(Span::styled("Write a prompt…", theme::muted_style()), inner);
    } else {
        let lines: Vec<_> = draft
            .rows
            .iter()
            .skip(first)
            .take(inner.height.into())
            .map(|line| Line::raw(*line))
            .collect();
        frame.render_widget(
            Paragraph::new(lines).style(Style::default().fg(theme::FG_PRIMARY)),
            inner,
        );
    }
    if focused {
        frame.set_cursor_position((inner.x + col as u16, inner.y + (row - first) as u16));
    }

    if !app.completions.is_empty() && focused {
        render_completions(frame, area, app);
    }
}

fn render_completions(frame: &mut Frame, input_area: Rect, app: &App) {
    let count = app.completions.len().min(8) as u16;
    let popup_h = count + 2;
    let popup_w = input_area.width.min(68);
    let y = input_area.y.saturating_sub(popup_h);
    let rect = Rect::new(input_area.x, y, popup_w, popup_h);

    frame.render_widget(Clear, rect);
    let items: Vec<ListItem> = app
        .completions
        .iter()
        .take(8)
        .enumerate()
        .map(|(i, item)| {
            let selected = i == app.completion_idx;
            let style = if selected {
                Style::default()
                    .fg(theme::ACCENT_INDIGO)
                    .bg(theme::BG_HIGHLIGHT)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme::FG_PRIMARY).bg(theme::BG_PANEL)
            };
            ListItem::new(Line::from(Span::styled(format!(" {item}"), style)))
        })
        .collect();

    let list = List::new(items).block(
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(theme::ACCENT_INDIGO))
            .title(Span::styled(" Tab to insert ", theme::muted_style()))
            .style(Style::default().bg(theme::BG_PANEL)),
    );
    frame.render_widget(list, rect);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cursor_follows_wide_and_combining_text_across_wraps() {
        let text = "ab界e\u{301}\nx";
        let draft = DraftLayout::new(text, "ab界".len(), 3);
        assert_eq!(draft.rows, ["ab", "界e\u{301}", "x"]);
        assert_eq!(draft.cursor, (1, 2));
        assert_eq!(DraftLayout::new("abc", 3, 3).cursor, (1, 0));
    }
}
