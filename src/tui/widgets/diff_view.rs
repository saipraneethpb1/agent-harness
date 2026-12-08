use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, List, ListItem, Paragraph, Wrap};

use crate::tui::app::{App, FocusPane};
use crate::tui::theme;

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let tab = app.active_tab_ref();
    let focused = app.focus == FocusPane::Diff && app.overlay.is_none();

    let branch = tab.git.branch.as_deref().unwrap_or("no-git");
    let title = format!(" Diff · {branch} ({} files) ", tab.git.files.len());
    let outer = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::border_style(focused))
        .title(Span::styled(title, theme::title_style(focused)))
        .style(Style::default().bg(theme::BG_SURFACE));

    let inner = outer.inner(area);
    frame.render_widget(outer, area);

    if !tab.git.is_repo {
        let p = Paragraph::new(Line::from(Span::styled(
            "  Not a git repository.",
            theme::muted_style(),
        )));
        frame.render_widget(p, inner);
        return;
    }

    if tab.git.files.is_empty() {
        let p = Paragraph::new(Line::from(Span::styled(
            "  Working tree clean.",
            Style::default().fg(theme::ACCENT_GREEN),
        )));
        frame.render_widget(p, inner);
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length((tab.git.files.len().min(7) + 1) as u16),
            Constraint::Min(4),
        ])
        .split(inner);

    let visible = usize::from(chunks[0].height.saturating_sub(1));
    let items: Vec<ListItem> = tab
        .git
        .files
        .iter()
        .enumerate()
        .skip((tab.diff_selected_file + 1).saturating_sub(visible))
        .take(visible)
        .map(|(i, f)| {
            let selected = i == tab.diff_selected_file;
            let status_color = match f.status.as_str() {
                "M" => theme::ACCENT_AMBER,
                "A" | "??" => theme::ACCENT_GREEN,
                "D" => theme::ACCENT_RED,
                _ => theme::ACCENT_INDIGO,
            };
            let bg = if selected {
                theme::BG_HIGHLIGHT
            } else {
                theme::BG_SURFACE
            };
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!(" {:<2} ", f.status),
                    Style::default()
                        .fg(status_color)
                        .bg(bg)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("{} ", f.path),
                    Style::default().fg(theme::FG_PRIMARY).bg(bg),
                ),
                Span::styled(
                    format!("+{}", f.additions),
                    Style::default().fg(theme::ACCENT_GREEN).bg(bg),
                ),
                Span::styled(" ", Style::default().bg(bg)),
                Span::styled(
                    format!("-{}", f.deletions),
                    Style::default().fg(theme::ACCENT_RED).bg(bg),
                ),
            ]))
        })
        .collect();

    let list = List::new(items).block(
        Block::default()
            .borders(Borders::BOTTOM)
            .border_style(Style::default().fg(theme::BORDER_NORMAL)),
    );
    frame.render_widget(list, chunks[0]);

    let patch_lines: Vec<Line<'static>> = tab
        .git
        .files
        .get(tab.diff_selected_file)
        .map(|f| {
            f.patch
                .lines()
                .map(|line| {
                    let style = if line.starts_with("+++") || line.starts_with("---") {
                        Style::default()
                            .fg(theme::FG_SECONDARY)
                            .add_modifier(Modifier::BOLD)
                    } else if line.starts_with("@@") {
                        Style::default().fg(theme::ACCENT_INDIGO)
                    } else if line.starts_with('+') {
                        Style::default().fg(theme::ACCENT_GREEN)
                    } else if line.starts_with('-') {
                        Style::default().fg(theme::ACCENT_RED)
                    } else {
                        Style::default().fg(theme::FG_PRIMARY)
                    };
                    Line::from(Span::styled(line.to_string(), style))
                })
                .collect()
        })
        .unwrap_or_default();

    let patch = Paragraph::new(patch_lines)
        .wrap(Wrap { trim: false })
        .scroll((u16::try_from(tab.diff_scroll).unwrap_or(u16::MAX), 0));
    frame.render_widget(patch, chunks[1]);
}
