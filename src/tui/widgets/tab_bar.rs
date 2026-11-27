use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::core::session::SessionStatus;
use crate::tui::app::App;
use crate::tui::theme;

const SPINNER: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let mut spans = vec![
        Span::styled(
            " ◈ OPGYRE ",
            Style::default()
                .fg(theme::BG_SURFACE)
                .bg(theme::ACCENT_INDIGO)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" ", Style::default().bg(theme::BG_PANEL)),
    ];

    let spinner_char = SPINNER[(app.tick as usize) % SPINNER.len()];

    for (idx, tab) in app.tabs.iter().enumerate() {
        let active = idx == app.active_tab;
        let agent_col = theme::agent_color(&tab.session.agent_id);
        let bg = if active {
            theme::BG_HIGHLIGHT
        } else {
            theme::BG_PANEL
        };

        let status_icon = match tab.session.status {
            SessionStatus::Running => Span::styled(
                format!("{spinner_char} "),
                Style::default().fg(theme::ACCENT_AMBER).bg(bg),
            ),
            SessionStatus::Error => {
                Span::styled("! ", Style::default().fg(theme::ACCENT_RED).bg(bg))
            }
            SessionStatus::Idle => Span::styled("● ", Style::default().fg(agent_col).bg(bg)),
        };

        let wt_tag = tab
            .session
            .worktree_branch
            .as_deref()
            .map(|b| format!(" [{b}]"))
            .unwrap_or_default();

        let label = format!("{}:{}{wt_tag}", idx + 1, tab.session.agent_id);

        if active {
            spans.push(Span::styled(" ", Style::default().bg(bg)));
            spans.push(status_icon);
            spans.push(Span::styled(
                format!("{label} "),
                Style::default()
                    .fg(theme::FG_PRIMARY)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ));
        } else {
            spans.push(Span::styled(" ", Style::default().bg(bg)));
            spans.push(status_icon);
            spans.push(Span::styled(
                format!("{label} "),
                Style::default().fg(theme::FG_MUTED).bg(bg),
            ));
        }
        spans.push(Span::styled(
            "│",
            Style::default()
                .fg(theme::BORDER_NORMAL)
                .bg(theme::BG_PANEL),
        ));
    }

    spans.push(Span::styled(
        "  + Ctrl+T",
        Style::default().fg(theme::FG_MUTED).bg(theme::BG_PANEL),
    ));

    let bar = Paragraph::new(Line::from(spans)).style(Style::default().bg(theme::BG_PANEL));
    frame.render_widget(bar, area);
}
