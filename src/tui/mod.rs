pub mod app;
pub mod markdown;
pub mod theme;
pub mod widgets;

use anyhow::Result;
use crossterm::cursor::Show;
use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event,
    EventStream,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use futures::StreamExt;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use std::io;
use std::time::Duration;

use crate::tui::app::App;

struct TerminalGuard;
impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(
            io::stdout(),
            DisableBracketedPaste,
            DisableMouseCapture,
            LeaveAlternateScreen,
            Show
        );
    }
}

pub async fn run_tui(mut app: App) -> Result<()> {
    let orig_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        drop(TerminalGuard);
        orig_hook(info);
    }));

    enable_raw_mode()?;
    let _guard = TerminalGuard;
    let mut stdout = io::stdout();
    execute!(
        stdout,
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste
    )?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let mut events = EventStream::new();
    let mut tick_interval = tokio::time::interval(Duration::from_millis(120));
    tick_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut git_interval = tokio::time::interval_at(
        tokio::time::Instant::now() + Duration::from_secs(8),
        Duration::from_secs(8),
    );
    git_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let res = loop {
        app.poll_background();

        if let Err(e) = terminal.draw(|frame| draw_ui(frame, &mut app)) {
            break Err(e.into());
        }

        if app.should_quit {
            break Ok(());
        }

        tokio::select! {
            maybe_ev = events.next() => {
                match maybe_ev {
                    Some(Ok(Event::Key(k))) if k.kind != crossterm::event::KeyEventKind::Release => app.handle_key(k),
                    Some(Ok(Event::Paste(text))) => app.paste(&text),
                    Some(Ok(Event::Mouse(m))) => app.handle_mouse(m),
                    Some(Ok(Event::Resize(_, _))) => {}
                    Some(Err(e)) => break Err(e.into()),
                    None => break Ok(()),
                    _ => {}
                }
            }
            Some(msg) = app.bg_rx.recv() => app.apply_background(msg),
            _ = git_interval.tick() => {
                let session = &app.active_tab_ref().session;
                app.spawn_git_refresh(session.id.clone(), session.cwd.clone());
            }
            _ = tick_interval.tick(), if app.tabs.iter().any(|tab| tab.running.is_some()) => {
                app.tick = app.tick.wrapping_add(1);
            }
        }
    };

    for tab in &mut app.tabs {
        if let Some(running) = &mut tab.running {
            running.cancel();
        }
        let _ = app.store.save_session(&tab.session);
    }

    res
}

fn draw_ui(frame: &mut ratatui::Frame, app: &mut App) {
    let area = frame.area();
    frame.render_widget(
        ratatui::widgets::Block::default()
            .style(ratatui::style::Style::default().bg(theme::BG_SURFACE)),
        area,
    );

    let draft =
        widgets::input::DraftLayout::new(&app.input, app.cursor, area.width.saturating_sub(2));
    let input_lines = draft.rows.len().clamp(1, 5) as u16;
    let input_height = input_lines + 2;

    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(6),
            Constraint::Length(u16::from(
                app.active_tab_ref().session.status != crate::core::session::SessionStatus::Idle,
            )),
            Constraint::Length(input_height),
            Constraint::Length(1),
        ])
        .split(area);

    widgets::tab_bar::render(frame, root[0], app);

    let scroll = if app.show_diff {
        let body = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(58), Constraint::Percentage(42)])
            .split(root[1]);
        let scroll = widgets::chat::render(frame, body[0], app);
        widgets::diff_view::render(frame, body[1], app);
        scroll
    } else {
        widgets::chat::render(frame, root[1], app)
    };

    widgets::activity::render(frame, root[2], app);
    widgets::input::render(frame, root[3], app, draft);
    app.active_tab_mut().chat_scroll = scroll;
    widgets::status_bar::render(frame, root[4], app);
    widgets::palette::render(frame, area, app);
}
