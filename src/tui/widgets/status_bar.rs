use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::core::event::PermissionMode;
use crate::core::session::SessionStatus;
use crate::tui::app::App;
use crate::tui::theme;

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let tab = app.active_tab_ref();
    let agent_col = theme::agent_color(&tab.session.agent_id);

    let mode_color = match tab.session.mode {
        PermissionMode::Auto => theme::ACCENT_GREEN,
        PermissionMode::AcceptEdits => theme::ACCENT_AMBER,
        PermissionMode::Plan => theme::ACCENT_VIOLET,
        PermissionMode::Default => theme::FG_SECONDARY,
    };

    let mut spans = vec![
        Span::styled(
            format!(" {} ", tab.session.agent_id),
            Style::default()
                .fg(theme::BG_SURFACE)
                .bg(agent_col)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" ", Style::default().bg(theme::BG_PANEL)),
    ];

    if let Some(model) = tab.session.display_model() {
        spans.push(Span::styled(
            format!(" {model} "),
            Style::default()
                .fg(theme::FG_PRIMARY)
                .bg(theme::BG_HIGHLIGHT)
                .add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(" ", Style::default().bg(theme::BG_PANEL)));
    }

    spans.push(Span::styled(
        format!(" {} ", tab.session.mode.label()),
        Style::default()
            .fg(mode_color)
            .bg(theme::BG_ELEVATED)
            .add_modifier(Modifier::BOLD),
    ));
    spans.push(Span::styled(" ", Style::default().bg(theme::BG_PANEL)));

    if let Some(branch) = &tab.git.branch {
        let dirty = if tab.git.files.is_empty() {
            String::new()
        } else {
            format!(" ({}Δ)", tab.git.files.len())
        };
        spans.push(Span::styled(
            format!("⎇ {branch}{dirty} "),
            Style::default().fg(theme::ACCENT_INDIGO),
        ));
    }

    let total_tok = tab.session.usage.total_tokens();
    if total_tok > 0 {
        let cost = tab
            .session
            .usage
            .cost_usd
            .map(|c| format!(" ${c:.3}"))
            .unwrap_or_default();
        spans.push(Span::styled(
            format!("· {total_tok} tok{cost} "),
            Style::default().fg(theme::FG_SECONDARY),
        ));
    }

    if let Some(notice) = &app.notice {
        spans.push(Span::styled(
            "│ ",
            Style::default().fg(theme::BORDER_NORMAL),
        ));
        spans.push(Span::styled(
            notice.clone(),
            Style::default()
                .fg(theme::ACCENT_AMBER)
                .add_modifier(Modifier::BOLD),
        ));
    } else if tab.session.status == SessionStatus::Running {
        spans.push(Span::styled(
            "│ Esc cancel · Ctrl+D diff · Ctrl+O tools",
            Style::default().fg(theme::FG_MUTED),
        ));
    } else {
        spans.push(Span::styled(
            "│ Ctrl+K palette · Ctrl+A agent · Ctrl+D diff · Shift+Tab mode",
            Style::default().fg(theme::FG_MUTED),
        ));
    }

    let bar = Paragraph::new(Line::from(spans)).style(Style::default().bg(theme::BG_PANEL));
    frame.render_widget(bar, area);
}
