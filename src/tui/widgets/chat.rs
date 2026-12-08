use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph, Wrap};

use crate::core::session::{Role, ToolStatus};
use crate::tui::app::{App, FocusPane};
use crate::tui::markdown::render_markdown;
use crate::tui::theme;

pub fn render(frame: &mut Frame, area: Rect, app: &App) -> usize {
    let tab = app.active_tab_ref();
    let focused = app.focus == FocusPane::Chat && app.overlay.is_none();

    let title = format!(" {} · {} ", tab.session.title, tab.session.cwd.display());
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::border_style(focused))
        .title(Span::styled(title, theme::title_style(focused)))
        .style(Style::default().bg(theme::BG_SURFACE));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    if tab.session.messages.is_empty() {
        render_welcome(frame, inner, app);
        return 0;
    }

    if inner.is_empty() {
        return 0;
    }
    let mut chunks = Vec::new();
    let mut total_lines = 0usize;
    let visible_height = usize::from(inner.height);
    let offset = if tab.auto_scroll { 0 } else { tab.chat_scroll };
    for msg in tab.session.messages.iter().rev() {
        let mut lines = Vec::new();
        match msg.role {
            Role::User => {
                lines.push(Line::from(vec![
                    Span::styled(
                        " ❯ you ",
                        Style::default()
                            .fg(theme::ACCENT_INDIGO)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        msg.timestamp.format("%H:%M").to_string(),
                        theme::muted_style(),
                    ),
                ]));
                for l in msg.content.lines() {
                    lines.push(Line::from(vec![
                        Span::raw("   "),
                        Span::styled(l.to_string(), Style::default().fg(theme::FG_PRIMARY)),
                    ]));
                }
                lines.push(Line::raw(""));
            }
            Role::System => {
                lines.push(Line::from(vec![
                    Span::styled("   ℹ ", Style::default().fg(theme::ACCENT_AMBER)),
                    Span::styled(
                        msg.content.lines().next().unwrap_or_default(),
                        theme::secondary_style(),
                    ),
                ]));
                lines.extend(
                    msg.content
                        .lines()
                        .skip(1)
                        .map(|line| Line::styled(format!("     {line}"), theme::secondary_style())),
                );
                lines.push(Line::raw(""));
            }
            Role::Assistant => {
                let agent_id = msg.agent_id.as_deref().unwrap_or(&tab.session.agent_id);
                let agent_col = theme::agent_color(agent_id);
                let mut header = vec![
                    Span::styled(
                        format!(" {agent_id} "),
                        Style::default().fg(agent_col).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        msg.timestamp.format("%H:%M").to_string(),
                        theme::muted_style(),
                    ),
                ];
                if let Some(m) = &msg.model {
                    header.push(Span::styled(format!(" · {m}"), theme::muted_style()));
                }
                lines.push(Line::from(header));

                if !msg.thinking.is_empty() {
                    if app.show_thinking {
                        lines.push(Line::from(Span::styled(
                            "   ╭─ thinking",
                            Style::default().fg(theme::ACCENT_VIOLET),
                        )));
                        for tl in msg.thinking.lines() {
                            lines.push(Line::from(vec![
                                Span::styled("   │ ", Style::default().fg(theme::BORDER_NORMAL)),
                                Span::styled(
                                    tl.to_string(),
                                    Style::default()
                                        .fg(theme::FG_SECONDARY)
                                        .add_modifier(Modifier::ITALIC),
                                ),
                            ]));
                        }
                        lines.push(Line::from(Span::styled(
                            "   ╰─",
                            Style::default().fg(theme::BORDER_NORMAL),
                        )));
                    } else {
                        let chars = msg.thinking.chars().count();
                        lines.push(Line::from(Span::styled(
                            format!("   ▸ thinking ({chars} chars · Ctrl+O to expand)"),
                            Style::default()
                                .fg(theme::FG_MUTED)
                                .add_modifier(Modifier::ITALIC),
                        )));
                    }
                }

                for tc in &msg.tool_calls {
                    let (icon, color) = match tc.status {
                        ToolStatus::Running => ("›", theme::ACCENT_AMBER),
                        ToolStatus::Success => ("✓", theme::ACCENT_GREEN),
                        ToolStatus::Error => ("✗", theme::ACCENT_RED),
                    };
                    let mut tool_header = vec![
                        Span::raw("   "),
                        Span::styled(format!("{icon} "), Style::default().fg(color)),
                        Span::styled(
                            tc.name.clone(),
                            Style::default()
                                .fg(theme::FG_PRIMARY)
                                .add_modifier(Modifier::BOLD),
                        ),
                    ];
                    if !tc.input_summary.is_empty() {
                        tool_header.push(Span::styled(
                            format!("  {}", tc.input_summary),
                            Style::default().fg(theme::FG_SECONDARY),
                        ));
                    }
                    lines.push(Line::from(tool_header));

                    if app.expand_tools && !tc.output.is_empty() {
                        for out_line in tc.output.lines().take(20) {
                            lines.push(Line::from(vec![
                                Span::styled("     │ ", Style::default().fg(theme::BORDER_NORMAL)),
                                Span::styled(
                                    out_line.to_string(),
                                    Style::default().fg(theme::FG_SECONDARY),
                                ),
                            ]));
                        }
                    }
                }

                if !msg.content.is_empty() {
                    for md_line in render_markdown(&msg.content) {
                        let mut indented = vec![Span::raw("   ")];
                        indented.extend(md_line.spans);
                        lines.push(Line::from(indented));
                    }
                }
                lines.push(Line::raw(""));
            }
        }
        let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false });
        let rows = paragraph.line_count(inner.width);
        total_lines += rows;
        chunks.push((paragraph, rows));
        if total_lines >= visible_height.saturating_add(offset) {
            break;
        }
    }

    let max_scroll = total_lines.saturating_sub(visible_height);
    let mut skip = max_scroll.saturating_sub(offset);
    let mut viewport = inner;
    for (paragraph, rows) in chunks.into_iter().rev() {
        if skip >= rows {
            skip -= rows;
            continue;
        }
        let height = (rows - skip).min(usize::from(viewport.height)) as u16;
        frame.render_widget(
            paragraph.scroll((u16::try_from(skip).unwrap_or(u16::MAX), 0)),
            Rect { height, ..viewport },
        );
        viewport.y += height;
        viewport.height -= height;
        skip = 0;
        if viewport.is_empty() {
            break;
        }
    }
    offset.min(max_scroll)
}

fn render_welcome(frame: &mut Frame, area: Rect, app: &App) {
    let tab = app.active_tab_ref();
    let accent = Style::default().fg(theme::agent_color(&tab.session.agent_id));
    let lines = vec![
        Line::raw(""),
        Line::from(vec![
            Span::raw("  "),
            Span::styled(&tab.session.agent_id, accent.add_modifier(Modifier::BOLD)),
            Span::styled("   New conversation", theme::secondary_style()),
        ]),
        Line::raw(""),
        Line::from(Span::styled(
            "  Describe a change or ask about this workspace.",
            theme::secondary_style(),
        )),
        Line::from(Span::styled(
            "  @  Reference a file     /  Browse commands",
            theme::muted_style(),
        )),
    ];
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}
