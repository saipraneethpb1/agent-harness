pub mod app;
pub mod markdown;
pub mod theme;
pub mod widgets;

use anyhow::Result;
use crossterm::event::{DisableMouseCapture, EnableMouseCapture, Event, EventStream};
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

pub async fn run_tui(mut app: App) -> Result<()> {
    let orig_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen, DisableMouseCapture);
        orig_hook(info);
    }));

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let mut events = EventStream::new();
    let mut tick_interval = tokio::time::interval(Duration::from_millis(50));

    let res = loop {
        app.poll_background();

        if let Err(e) = terminal.draw(|frame| draw_ui(frame, &app)) {
            break Err(e.into());
        }

        if app.should_quit {
            break Ok(());
        }

        tokio::select! {
            maybe_ev = events.next() => {
                match maybe_ev {
                    Some(Ok(Event::Key(k))) => app.handle_key(k),
                    Some(Ok(Event::Mouse(m))) => app.handle_mouse(m),
                    Some(Ok(Event::Resize(_, _))) => {}
                    Some(Err(e)) => break Err(e.into()),
                    None => break Ok(()),
                    _ => {}
                }
            }
            _ = tick_interval.tick() => {
                app.on_tick();
            }
        }
    };

    for tab in &mut app.tabs {
        if let Some(running) = &mut tab.running {
            running.cancel();
        }
        let _ = app.store.save_session(&tab.session);
    }

    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;

    res
}

fn draw_ui(frame: &mut ratatui::Frame, app: &App) {
    let area = frame.area();
    frame.render_widget(
        ratatui::widgets::Block::default()
            .style(ratatui::style::Style::default().bg(theme::BG_SURFACE)),
        area,
    );

    let input_lines = app.input.lines().count().clamp(1, 5) as u16;
    let input_height = input_lines + 2;

    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(6),
            Constraint::Length(2),
            Constraint::Length(input_height),
            Constraint::Length(1),
        ])
        .split(area);

    widgets::tab_bar::render(frame, root[0], app);

    if app.show_diff {
        let body = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(58), Constraint::Percentage(42)])
            .split(root[1]);
        widgets::chat::render(frame, body[0], app);
        widgets::diff_view::render(frame, body[1], app);
    } else {
        widgets::chat::render(frame, root[1], app);
    }

    widgets::mascot::render(frame, root[2], app);
    widgets::input::render(frame, root[3], app);
    widgets::status_bar::render(frame, root[4], app);
    widgets::palette::render(frame, area, app);
}
