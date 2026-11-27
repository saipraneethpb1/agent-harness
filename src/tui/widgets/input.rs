use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, Paragraph, Wrap};

use crate::tui::app::{App, FocusPane};
use crate::tui::theme;

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let focused = app.focus == FocusPane::Input && app.overlay.is_none();
    let tab = app.active_tab_ref();

    let title = format!(
        " Prompt ({}) · Enter send · Alt+Enter newline · / commands · @ files ",
        tab.session.agent_id
    );
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme::border_style(focused))
        .title(Span::styled(title, theme::secondary_style()))
        .style(Style::default().bg(theme::BG_PANEL));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let text = if app.input.is_empty() {
        Line::from(Span::styled(
            "Ask your coding agent anything, or type /help ...",
            theme::muted_style(),
        ))
    } else {
        Line::from(Span::styled(
            app.input.clone(),
            Style::default().fg(theme::FG_PRIMARY),
        ))
    };

    let paragraph = if app.input.contains('\n') {
        let lines: Vec<Line<'static>> = app
            .input
            .split('\n')
            .map(|l| {
                Line::from(Span::styled(
                    l.to_string(),
                    Style::default().fg(theme::FG_PRIMARY),
                ))
            })
            .collect();
        Paragraph::new(lines).wrap(Wrap { trim: false })
    } else {
        Paragraph::new(text).wrap(Wrap { trim: false })
    };

    frame.render_widget(paragraph, inner);

    if focused {
        let before_cursor = &app.input[..app.cursor.min(app.input.len())];
        let lines_before: Vec<&str> = before_cursor.split('\n').collect();
        let row = (lines_before.len().saturating_sub(1)) as u16;
        let col = lines_before.last().map(|s| s.chars().count()).unwrap_or(0) as u16;
        let cx = inner
            .x
            .saturating_add(col.min(inner.width.saturating_sub(1)));
        let cy = inner
            .y
            .saturating_add(row.min(inner.height.saturating_sub(1)));
        frame.set_cursor_position((cx, cy));
    }

    if !app.completions.is_empty() && focused {
        render_completions(frame, area, app);
    }
}

fn render_completions(frame: &mut Frame, input_area: Rect, app: &App) {
    let count = app.completions.len().min(8) as u16;
    let popup_h = count + 2;
    let popup_w = input_area.width.min(64);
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
                    .fg(theme::ACCENT_CYAN)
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
            .border_style(Style::default().fg(theme::ACCENT_CYAN))
            .title(Span::styled(" Tab to insert ", theme::muted_style()))
            .style(Style::default().bg(theme::BG_PANEL)),
    );
    frame.render_widget(list, rect);
}
