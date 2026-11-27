use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, Paragraph};

use crate::tui::app::{App, Overlay};
use crate::tui::theme;

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let Some(overlay) = &app.overlay else {
        return;
    };

    let popup = centered_rect(68, 65, area);
    frame.render_widget(Clear, popup);

    match overlay {
        Overlay::CommandPalette {
            query,
            selected,
            items,
        } => {
            let block = Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(theme::ACCENT_CYAN))
                .title(Span::styled(
                    " Command Palette (Esc to close) ",
                    theme::title_style(),
                ))
                .style(Style::default().bg(theme::BG_PANEL));
            let inner = block.inner(popup);
            frame.render_widget(block, popup);

            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Length(2), Constraint::Min(3)])
                .split(inner);

            let search = Paragraph::new(Line::from(vec![
                Span::styled(" > ", Style::default().fg(theme::ACCENT_CYAN)),
                Span::styled(query.clone(), Style::default().fg(theme::FG_PRIMARY)),
            ]))
            .block(
                Block::default()
                    .borders(Borders::BOTTOM)
                    .border_style(Style::default().fg(theme::BORDER_NORMAL)),
            );
            frame.render_widget(search, chunks[0]);

            let list_items: Vec<ListItem> = items
                .iter()
                .enumerate()
                .map(|(i, (cmd, desc))| {
                    let sel = i == *selected;
                    let bg = if sel {
                        theme::BG_HIGHLIGHT
                    } else {
                        theme::BG_PANEL
                    };
                    ListItem::new(Line::from(vec![
                        Span::styled(
                            format!(" {:<20}", cmd),
                            Style::default()
                                .fg(theme::ACCENT_CYAN)
                                .bg(bg)
                                .add_modifier(if sel {
                                    Modifier::BOLD
                                } else {
                                    Modifier::empty()
                                }),
                        ),
                        Span::styled(
                            desc.clone(),
                            Style::default().fg(theme::FG_SECONDARY).bg(bg),
                        ),
                    ]))
                })
                .collect();
            frame.render_widget(List::new(list_items), chunks[1]);
        }
        Overlay::AgentPicker { selected } => {
            let block = Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(theme::ACCENT_CYAN))
                .title(Span::styled(
                    " Switch Local Agent (Enter select · Esc close) ",
                    theme::title_style(),
                ))
                .style(Style::default().bg(theme::BG_PANEL));
            let inner = block.inner(popup);
            frame.render_widget(block, popup);

            let items: Vec<ListItem> = app
                .registry
                .all()
                .iter()
                .enumerate()
                .map(|(i, a)| {
                    let info = a.info();
                    let sel = i == *selected;
                    let bg = if sel {
                        theme::BG_HIGHLIGHT
                    } else {
                        theme::BG_PANEL
                    };
                    let dot = if info.available { "●" } else { "○" };
                    let dot_col = if info.available {
                        theme::agent_color(&info.id)
                    } else {
                        theme::FG_MUTED
                    };
                    let ver = info.version.as_deref().unwrap_or(if info.available {
                        "installed"
                    } else {
                        "not found"
                    });
                    ListItem::new(Line::from(vec![
                        Span::styled(format!(" {dot} "), Style::default().fg(dot_col).bg(bg)),
                        Span::styled(
                            format!("{:<10} ", info.id),
                            Style::default()
                                .fg(theme::FG_PRIMARY)
                                .bg(bg)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            format!("{:<18} ", info.name),
                            Style::default().fg(theme::FG_SECONDARY).bg(bg),
                        ),
                        Span::styled(
                            format!("{ver} · {}", info.provider_hint),
                            Style::default().fg(theme::FG_MUTED).bg(bg),
                        ),
                    ]))
                })
                .collect();
            frame.render_widget(List::new(items), inner);
        }
        Overlay::SessionPicker { sessions, selected } => {
            let block = Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(theme::ACCENT_CYAN))
                .title(Span::styled(
                    " Resume Session (Enter open · Esc close) ",
                    theme::title_style(),
                ))
                .style(Style::default().bg(theme::BG_PANEL));
            let inner = block.inner(popup);
            frame.render_widget(block, popup);

            if sessions.is_empty() {
                frame.render_widget(
                    Paragraph::new(Span::styled(
                        " No saved sessions yet.",
                        theme::muted_style(),
                    )),
                    inner,
                );
                return;
            }

            let items: Vec<ListItem> = sessions
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let sel = i == *selected;
                    let bg = if sel {
                        theme::BG_HIGHLIGHT
                    } else {
                        theme::BG_PANEL
                    };
                    ListItem::new(Line::from(vec![
                        Span::styled(
                            format!(" {:<9} ", s.agent_id),
                            Style::default()
                                .fg(theme::agent_color(&s.agent_id))
                                .bg(bg)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            format!("{:<32} ", s.title),
                            Style::default().fg(theme::FG_PRIMARY).bg(bg),
                        ),
                        Span::styled(
                            format!(
                                "{} msgs · {}",
                                s.message_count,
                                s.updated_at.format("%m-%d %H:%M")
                            ),
                            Style::default().fg(theme::FG_MUTED).bg(bg),
                        ),
                    ]))
                })
                .collect();
            frame.render_widget(List::new(items), inner);
        }
    }
}

fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let vert = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vert[1])[1]
}
