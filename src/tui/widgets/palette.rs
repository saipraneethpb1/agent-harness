use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, List, ListItem, Paragraph};

use crate::tui::app::{App, Overlay, filter_models};
use crate::tui::theme;

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let Some(overlay) = &app.overlay else {
        return;
    };

    let (w_pct, h_pct) = match overlay {
        Overlay::AgentPicker {
            is_startup: true, ..
        } => (72, 62),
        Overlay::ModelPicker { .. } => (76, 68),
        _ => (68, 64),
    };
    let popup = centered_rect(w_pct, h_pct, area);
    frame.render_widget(Clear, popup);

    match overlay {
        Overlay::CommandPalette {
            query,
            selected,
            items,
        } => {
            let block = Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(theme::ACCENT_INDIGO))
                .title(Span::styled(
                    " Command Palette ",
                    theme::modal_title_style(),
                ))
                .style(Style::default().bg(theme::BG_PANEL));
            let inner = block.inner(popup);
            frame.render_widget(block, popup);

            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(2),
                    Constraint::Min(3),
                    Constraint::Length(1),
                ])
                .split(inner);

            let search_span = if query.is_empty() {
                Span::styled("Filter commands...", theme::muted_style())
            } else {
                Span::styled(query.clone(), Style::default().fg(theme::FG_PRIMARY))
            };
            let search = Paragraph::new(Line::from(vec![
                Span::styled(" ❯ ", Style::default().fg(theme::ACCENT_INDIGO)),
                search_span,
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
                    let marker = if sel { "▸ " } else { "  " };
                    ListItem::new(Line::from(vec![
                        Span::styled(
                            format!(" {marker}"),
                            Style::default().fg(theme::ACCENT_INDIGO).bg(bg),
                        ),
                        Span::styled(
                            format!("{:<20}", cmd),
                            Style::default()
                                .fg(if sel {
                                    theme::FG_PRIMARY
                                } else {
                                    theme::ACCENT_INDIGO
                                })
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

            render_footer(frame, chunks[2], "↑/↓ select · Enter run · Esc close");
        }
        Overlay::AgentPicker {
            selected,
            is_startup,
        } => {
            let title = if *is_startup {
                " ◈ OPGYRE "
            } else {
                " Switch Local Agent "
            };
            let block = Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(theme::ACCENT_INDIGO))
                .title(Span::styled(title, theme::modal_title_style()))
                .style(Style::default().bg(theme::BG_PANEL));
            let inner = block.inner(popup);
            frame.render_widget(block, popup);

            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(if *is_startup { 3 } else { 2 }),
                    Constraint::Min(3),
                    Constraint::Length(1),
                ])
                .split(inner);

            if *is_startup {
                let header = Paragraph::new(vec![
                    Line::from(vec![
                        Span::styled(
                            "  Select a local coding agent",
                            Style::default()
                                .fg(theme::FG_PRIMARY)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled("  ·  local subscriptions", theme::muted_style()),
                    ]),
                    Line::from(Span::styled(
                        "  Pick which installed CLI agent to launch for this workspace.",
                        theme::secondary_style(),
                    )),
                ])
                .block(
                    Block::default()
                        .borders(Borders::BOTTOM)
                        .border_style(Style::default().fg(theme::BORDER_NORMAL)),
                );
                frame.render_widget(header, chunks[0]);
            } else {
                let header = Paragraph::new(Line::from(Span::styled(
                    "  Choose an installed local coding agent for the active tab.",
                    theme::secondary_style(),
                )))
                .block(
                    Block::default()
                        .borders(Borders::BOTTOM)
                        .border_style(Style::default().fg(theme::BORDER_NORMAL)),
                );
                frame.render_widget(header, chunks[0]);
            }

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
                    let marker = if sel { "▸" } else { " " };
                    let dot = if info.available { "●" } else { "○" };
                    let dot_col = if info.available {
                        theme::agent_color(&info.id)
                    } else {
                        theme::FG_MUTED
                    };
                    let id_col = if info.available {
                        theme::FG_PRIMARY
                    } else {
                        theme::FG_MUTED
                    };
                    let ver = info.version.as_deref().unwrap_or(if info.available {
                        "ready"
                    } else {
                        "not installed"
                    });
                    ListItem::new(Line::from(vec![
                        Span::styled(
                            format!(" {marker} "),
                            Style::default().fg(theme::ACCENT_INDIGO).bg(bg),
                        ),
                        Span::styled(format!("{dot} "), Style::default().fg(dot_col).bg(bg)),
                        Span::styled(
                            format!("{:<10} ", info.id),
                            Style::default()
                                .fg(id_col)
                                .bg(bg)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            format!("{:<18} ", info.name),
                            Style::default()
                                .fg(if info.available {
                                    theme::FG_SECONDARY
                                } else {
                                    theme::FG_MUTED
                                })
                                .bg(bg),
                        ),
                        Span::styled(
                            format!("{ver} · {}", info.provider_hint),
                            Style::default().fg(theme::FG_MUTED).bg(bg),
                        ),
                    ]))
                })
                .collect();
            frame.render_widget(List::new(items), chunks[1]);

            let footer_hint = if *is_startup {
                "↑/↓ select · Enter launch · Esc dismiss"
            } else {
                "↑/↓ select · Enter switch · Esc close"
            };
            render_footer(frame, chunks[2], footer_hint);
        }
        Overlay::ModelPicker {
            agent_id,
            query,
            models,
            loading,
            selected,
        } => {
            let title = format!(" Models · {agent_id} ");
            let block = Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(theme::ACCENT_INDIGO))
                .title(Span::styled(title, theme::modal_title_style()))
                .style(Style::default().bg(theme::BG_PANEL));
            let inner = block.inner(popup);
            frame.render_widget(block, popup);

            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(2),
                    Constraint::Min(3),
                    Constraint::Length(1),
                ])
                .split(inner);

            let search_text = if query.is_empty() {
                Span::styled(
                    "Type to filter or enter a custom model ID...",
                    theme::muted_style(),
                )
            } else {
                Span::styled(query.clone(), Style::default().fg(theme::FG_PRIMARY))
            };
            let search = Paragraph::new(Line::from(vec![
                Span::styled(" / ", Style::default().fg(theme::ACCENT_INDIGO)),
                search_text,
            ]))
            .block(
                Block::default()
                    .borders(Borders::BOTTOM)
                    .border_style(Style::default().fg(theme::BORDER_NORMAL)),
            );
            frame.render_widget(search, chunks[0]);

            render_footer(
                frame,
                chunks[2],
                "↑/↓ select · Enter apply · Ctrl+R refresh · Esc close",
            );

            if *loading {
                frame.render_widget(
                    Paragraph::new(Span::styled(
                        format!("  Fetching available models from {agent_id}..."),
                        Style::default().fg(theme::ACCENT_AMBER),
                    )),
                    chunks[1],
                );
                return;
            }

            let filtered = filter_models(models, query);
            if filtered.is_empty() {
                let msg = if query.trim().is_empty() {
                    "  No models returned. Type any model ID and press Enter.".to_string()
                } else {
                    format!(
                        "  No matches — press Enter to use custom model '{}'",
                        query.trim()
                    )
                };
                frame.render_widget(
                    Paragraph::new(Span::styled(msg, Style::default().fg(theme::FG_SECONDARY))),
                    chunks[1],
                );
                return;
            }

            let active_model = app.active_tab_ref().session.model.as_deref().unwrap_or("");
            let visible_rows = chunks[1].height as usize;
            let start = if *selected >= visible_rows && visible_rows > 0 {
                selected + 1 - visible_rows
            } else {
                0
            };

            let items: Vec<ListItem> = filtered
                .iter()
                .enumerate()
                .skip(start)
                .take(visible_rows.max(1))
                .map(|(i, m)| {
                    let sel = i == *selected;
                    let is_active = m.id == active_model;
                    let bg = if sel {
                        theme::BG_HIGHLIGHT
                    } else {
                        theme::BG_PANEL
                    };
                    let cursor_mark = if sel { "▸" } else { " " };
                    let active_dot = if is_active { "●" } else { " " };
                    let dot_col = if is_active {
                        theme::ACCENT_GREEN
                    } else {
                        theme::FG_MUTED
                    };

                    let mut row = vec![
                        Span::styled(
                            format!(" {cursor_mark} "),
                            Style::default().fg(theme::ACCENT_INDIGO).bg(bg),
                        ),
                        Span::styled(
                            format!("{active_dot} "),
                            Style::default().fg(dot_col).bg(bg),
                        ),
                        Span::styled(
                            format!("{:<22} ", m.display_name),
                            Style::default().fg(theme::FG_PRIMARY).bg(bg).add_modifier(
                                if sel || is_active {
                                    Modifier::BOLD
                                } else {
                                    Modifier::empty()
                                },
                            ),
                        ),
                    ];
                    if !m.id.is_empty() {
                        row.push(Span::styled(
                            format!("{:<24} ", m.id),
                            Style::default().fg(theme::FG_MUTED).bg(bg),
                        ));
                    }
                    if !m.label.is_empty() && m.label != m.display_name {
                        row.push(Span::styled(
                            m.label.clone(),
                            Style::default().fg(theme::FG_SECONDARY).bg(bg),
                        ));
                    }
                    ListItem::new(Line::from(row))
                })
                .collect();
            frame.render_widget(List::new(items), chunks[1]);
        }
        Overlay::SessionPicker { sessions, selected } => {
            let block = Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(theme::ACCENT_INDIGO))
                .title(Span::styled(" Resume Session ", theme::modal_title_style()))
                .style(Style::default().bg(theme::BG_PANEL));
            let inner = block.inner(popup);
            frame.render_widget(block, popup);

            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(3), Constraint::Length(1)])
                .split(inner);

            render_footer(frame, chunks[1], "↑/↓ select · Enter open · Esc close");

            if sessions.is_empty() {
                frame.render_widget(
                    Paragraph::new(Span::styled(
                        "  No saved sessions yet.",
                        theme::muted_style(),
                    )),
                    chunks[0],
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
                    let marker = if sel { "▸" } else { " " };
                    ListItem::new(Line::from(vec![
                        Span::styled(
                            format!(" {marker} "),
                            Style::default().fg(theme::ACCENT_INDIGO).bg(bg),
                        ),
                        Span::styled(
                            format!("{:<9} ", s.agent_id),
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
            frame.render_widget(List::new(items), chunks[0]);
        }
    }
}

fn render_footer(frame: &mut Frame, area: Rect, hint: &str) {
    let footer = Paragraph::new(Line::from(vec![
        Span::styled("  ", Style::default().bg(theme::BG_ELEVATED)),
        Span::styled(
            hint,
            Style::default().fg(theme::FG_MUTED).bg(theme::BG_ELEVATED),
        ),
    ]))
    .style(Style::default().bg(theme::BG_ELEVATED));
    frame.render_widget(footer, area);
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
