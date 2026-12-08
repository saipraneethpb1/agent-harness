use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
};

use crate::core::session::SessionStatus;
use crate::tui::{app::App, theme};

const FRAMES: [&str; 8] = ["⠋", "⠙", "⠹", "⠸", "⠴", "⠦", "⠧", "⠇"];

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let tab = app.active_tab_ref();
    let accent = Style::default().fg(theme::agent_color(&tab.session.agent_id));
    let line = match tab.session.status {
        SessionStatus::Running => {
            let label = tab
                .session
                .active_running_tool()
                .map_or("Working", |tool| tool.name.as_str());
            let secs = tab
                .turn_started_at
                .map_or(0, |start| start.elapsed().as_secs());
            Line::from(vec![
                Span::styled(
                    format!(" {} ", FRAMES[app.tick as usize % FRAMES.len()]),
                    accent,
                ),
                Span::styled(label, theme::secondary_style()),
                Span::styled(
                    format!("   {}:{:02}   Esc cancel", secs / 60, secs % 60),
                    theme::muted_style(),
                ),
            ])
        }
        SessionStatus::Error => Line::from(vec![
            Span::styled(" ! ", Style::default().fg(theme::ACCENT_RED)),
            Span::raw(
                tab.session
                    .last_error
                    .as_deref()
                    .unwrap_or("Turn failed")
                    .lines()
                    .next()
                    .unwrap_or_default(),
            ),
        ]),
        SessionStatus::Idle => return,
    };
    frame.render_widget(line, area);
}
