use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};

use crate::core::session::{Role, SessionStatus, ToolStatus};
use crate::tui::app::{App, FocusPane};
use crate::tui::markdown::render_markdown;
use crate::tui::theme;

const SPINNER: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let tab = app.active_tab_ref();
    let focused = app.focus == FocusPane::Chat;

    let title = format!(" {} · {} ", tab.session.title, tab.session.cwd.display());
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme::border_style(focused))
        .title(Span::styled(title, theme::title_style()))
        .style(Style::default().bg(theme::BG_SURFACE));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    if tab.session.messages.is_empty() {
        render_welcome(frame, inner, app);
        return;
    }

    let mut lines: Vec<Line<'static>> = Vec::new();
    let spinner = SPINNER[(app.tick as usize) % SPINNER.len()];

    for msg in &tab.session.messages {
        match msg.role {
            Role::User => {
                lines.push(Line::from(vec![
                    Span::styled(
                        "❯ you ",
                        Style::default()
                            .fg(theme::ACCENT_CYAN)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        msg.timestamp.format("%H:%M").to_string(),
                        theme::muted_style(),
                    ),
                ]));
                for l in msg.content.lines() {
                    lines.push(Line::from(vec![
                        Span::raw("  "),
                        Span::styled(l.to_string(), Style::default().fg(theme::FG_PRIMARY)),
                    ]));
                }
                lines.push(Line::raw(""));
            }
            Role::System => {
                lines.push(Line::from(vec![
                    Span::styled("  ℹ ", Style::default().fg(theme::ACCENT_AMBER)),
                    Span::styled(
                        msg.content.clone(),
                        Style::default().fg(theme::FG_SECONDARY),
                    ),
                ]));
                lines.push(Line::raw(""));
            }
            Role::Assistant => {
                let agent_col = theme::agent_color(&tab.session.agent_id);
                lines.push(Line::from(vec![
                    Span::styled(
                        format!("◆ {} ", tab.session.agent_id),
                        Style::default().fg(agent_col).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        msg.timestamp.format("%H:%M").to_string(),
                        theme::muted_style(),
                    ),
                ]));

                if !msg.thinking.is_empty() {
                    if app.show_thinking {
                        lines.push(Line::from(Span::styled(
                            "  ┌ thinking",
                            Style::default().fg(theme::ACCENT_VIOLET),
                        )));
                        for tl in msg.thinking.lines() {
                            lines.push(Line::from(vec![
                                Span::styled("  │ ", Style::default().fg(theme::FG_MUTED)),
                                Span::styled(
                                    tl.to_string(),
                                    Style::default()
                                        .fg(theme::FG_SECONDARY)
                                        .add_modifier(Modifier::ITALIC),
                                ),
                            ]));
                        }
                        lines.push(Line::from(Span::styled(
                            "  └",
                            Style::default().fg(theme::FG_MUTED),
                        )));
                    } else {
                        let chars = msg.thinking.chars().count();
                        lines.push(Line::from(Span::styled(
                            format!("  ▸ thinking ({chars} chars · Ctrl+O to expand)"),
                            Style::default()
                                .fg(theme::FG_MUTED)
                                .add_modifier(Modifier::ITALIC),
                        )));
                    }
                }

                for tc in &msg.tool_calls {
                    let (icon, color) = match tc.status {
                        ToolStatus::Running => (spinner, theme::ACCENT_AMBER),
                        ToolStatus::Success => ("✓", theme::ACCENT_GREEN),
                        ToolStatus::Error => ("✗", theme::ACCENT_RED),
                    };
                    let mut header = vec![
                        Span::raw("  "),
                        Span::styled(format!("{icon} "), Style::default().fg(color)),
                        Span::styled(
                            tc.name.clone(),
                            Style::default()
                                .fg(theme::FG_PRIMARY)
                                .add_modifier(Modifier::BOLD),
                        ),
                    ];
                    if !tc.input_summary.is_empty() {
                        header.push(Span::styled(
                            format!("  {}", tc.input_summary),
                            Style::default().fg(theme::FG_SECONDARY),
                        ));
                    }
                    lines.push(Line::from(header));

                    if app.expand_tools && !tc.output.is_empty() {
                        for out_line in tc.output.lines().take(20) {
                            lines.push(Line::from(vec![
                                Span::styled("    │ ", Style::default().fg(theme::FG_MUTED)),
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
                        let mut indented = vec![Span::raw("  ")];
                        indented.extend(md_line.spans);
                        lines.push(Line::from(indented));
                    }
                } else if tab.session.status == SessionStatus::Running {
                    lines.push(Line::from(Span::styled(
                        format!("  {spinner} working..."),
                        Style::default().fg(theme::ACCENT_AMBER),
                    )));
                }
                lines.push(Line::raw(""));
            }
        }
    }

    let total_lines = lines.len();
    let visible_height = inner.height as usize;
    let max_scroll = total_lines.saturating_sub(visible_height);
    let scroll = if tab.auto_scroll {
        max_scroll
    } else {
        tab.chat_scroll.min(max_scroll)
    };

    let paragraph = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .scroll((scroll as u16, 0));

    frame.render_widget(paragraph, inner);
}

fn render_welcome(frame: &mut Frame, area: Rect, app: &App) {
    let mut lines = vec![
        Line::raw(""),
        Line::from(Span::styled(
            "  OPGYRE — Multi-Agent Coding Harness",
            Style::default()
                .fg(theme::ACCENT_CYAN)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "  Fast Rust-native workspace connected to your local subscriptions.",
            Style::default().fg(theme::FG_SECONDARY),
        )),
        Line::raw(""),
        Line::from(Span::styled(
            "  Detected Local Agents:",
            Style::default()
                .fg(theme::FG_PRIMARY)
                .add_modifier(Modifier::BOLD),
        )),
    ];

    for adapter in app.registry.all() {
        let info = adapter.info();
        if info.available {
            let ver = info.version.as_deref().unwrap_or("ready");
            lines.push(Line::from(vec![
                Span::styled("    ● ", Style::default().fg(theme::agent_color(&info.id))),
                Span::styled(
                    format!("{:<10}", info.id),
                    Style::default()
                        .fg(theme::FG_PRIMARY)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(" {} ", info.name),
                    Style::default().fg(theme::FG_SECONDARY),
                ),
                Span::styled(format!("({ver})"), Style::default().fg(theme::FG_MUTED)),
            ]));
        } else {
            lines.push(Line::from(vec![
                Span::styled("    ○ ", Style::default().fg(theme::FG_MUTED)),
                Span::styled(format!("{:<10}", info.id), theme::muted_style()),
                Span::styled(" not installed", theme::muted_style()),
            ]));
        }
    }

    lines.push(Line::raw(""));
    lines.push(Line::from(Span::styled(
        "  Quick Actions:",
        Style::default()
            .fg(theme::FG_PRIMARY)
            .add_modifier(Modifier::BOLD),
    )));
    for (key, desc) in [
        ("Ctrl+A / /agent <id>", "Switch local agent subscription"),
        ("Ctrl+T / /new [agent]", "Open a parallel session tab"),
        ("/worktree <name>", "Isolate session in a new git worktree"),
        (
            "/handoff <agent>",
            "Hand off context + git diff to another agent",
        ),
        ("Ctrl+D / /diff", "Toggle live git diff viewer"),
        ("@file", "Fuzzy-mention workspace files in your prompt"),
        ("Ctrl+K", "Open command palette"),
    ] {
        lines.push(Line::from(vec![
            Span::styled(
                format!("    {:<24}", key),
                Style::default().fg(theme::ACCENT_CYAN),
            ),
            Span::styled(desc, Style::default().fg(theme::FG_SECONDARY)),
        ]));
    }

    let p = Paragraph::new(lines).wrap(Wrap { trim: false });
    frame.render_widget(p, area);
}
