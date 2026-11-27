use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::core::session::SessionStatus;
use crate::tui::app::App;
use crate::tui::theme;

const WORKING_VERBS: &[&str] = &[
    "tinkering",
    "weaving",
    "orbiting",
    "synthesizing",
    "forging",
];

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    if area.height < 2 {
        return;
    }

    let tab = app.active_tab_ref();
    let agent_id = tab.session.agent_id.as_str();
    let agent_col = theme::agent_color(agent_id);
    let model_display = tab.session.display_model();

    let (top_art, bot_art, line1_right, line2_right) = match tab.session.status {
        SessionStatus::Running => {
            let frame_idx = ((app.tick / 3) as usize) % 6;
            let (top, bot) = running_art(frame_idx, agent_col);
            let elapsed = tab
                .turn_started_at
                .map(|t| format_elapsed(t.elapsed().as_secs()))
                .unwrap_or_else(|| "0s".to_string());
            let dots = match (app.tick / 8) % 3 {
                0 => ".",
                1 => "..",
                _ => "...",
            };

            let (status_spans, sub_spans) = if let Some(tc) = tab.session.active_running_tool() {
                let mut l1 = vec![
                    Span::styled(
                        format!("running {}{dots}", tc.name),
                        Style::default()
                            .fg(theme::ACCENT_AMBER)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled("  ·  ", theme::muted_style()),
                    Span::styled(elapsed, Style::default().fg(theme::FG_SECONDARY)),
                ];
                if let Some(m) = &model_display {
                    l1.push(Span::styled("  ·  ", theme::muted_style()));
                    l1.push(Span::styled(m.clone(), theme::muted_style()));
                }

                let sub = if !tc.input_summary.is_empty() {
                    let preview = truncate_chars(&tc.input_summary, 56);
                    vec![
                        Span::styled(preview, theme::muted_style()),
                        Span::styled("  ·  Esc cancel", theme::muted_style()),
                    ]
                } else {
                    vec![
                        Span::styled(agent_id.to_string(), Style::default().fg(agent_col)),
                        Span::styled("  ·  Esc cancel", theme::muted_style()),
                    ]
                };
                (l1, sub)
            } else {
                let verb = WORKING_VERBS[((app.tick / 48) as usize) % WORKING_VERBS.len()];
                let mut l1 = vec![
                    Span::styled(
                        format!("{verb}{dots}"),
                        Style::default()
                            .fg(theme::ACCENT_INDIGO)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled("  ·  ", theme::muted_style()),
                    Span::styled(elapsed, Style::default().fg(theme::FG_SECONDARY)),
                ];
                if let Some(m) = &model_display {
                    l1.push(Span::styled("  ·  ", theme::muted_style()));
                    l1.push(Span::styled(m.clone(), theme::muted_style()));
                }

                let sub = vec![
                    Span::styled(agent_id.to_string(), Style::default().fg(agent_col)),
                    Span::styled("  ·  Esc cancel · Ctrl+O tools", theme::muted_style()),
                ];
                (l1, sub)
            };

            (top, bot, status_spans, sub_spans)
        }
        SessionStatus::Error => {
            let top = vec![
                Span::styled("  ! ", Style::default().fg(theme::ACCENT_RED)),
                Span::styled("╭", Style::default().fg(theme::ACCENT_RED)),
                Span::styled(
                    "◈",
                    Style::default()
                        .fg(theme::ACCENT_RED)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled("╮", Style::default().fg(theme::ACCENT_RED)),
                Span::styled(" !  ", Style::default().fg(theme::ACCENT_RED)),
            ];
            let bot = vec![
                Span::styled("  ╰─◌", Style::default().fg(theme::ACCENT_RED)),
                Span::styled(
                    "×",
                    Style::default()
                        .fg(theme::ACCENT_RED)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled("◌─╯  ", Style::default().fg(theme::ACCENT_RED)),
            ];
            let l1 = vec![
                Span::styled(
                    "error",
                    Style::default()
                        .fg(theme::ACCENT_RED)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(" · ", theme::muted_style()),
                Span::styled(agent_id.to_string(), Style::default().fg(agent_col)),
            ];
            let err_preview = tab
                .session
                .last_error
                .as_deref()
                .map(|e| truncate_chars(e, 64))
                .unwrap_or_else(|| "turn failed — send a prompt to retry".to_string());
            let l2 = vec![Span::styled(err_preview, theme::muted_style())];
            (top, bot, l1, l2)
        }
        SessionStatus::Idle if !app.input.is_empty() => {
            let perk = (app.tick / 8).is_multiple_of(2);
            let (s_left, s_right, core) = if perk {
                ("✦", "✧", "●")
            } else {
                ("✧", "✦", "◉")
            };
            let top = vec![
                Span::styled(
                    format!("  {s_left} "),
                    Style::default().fg(theme::ACCENT_INDIGO),
                ),
                Span::styled("╭", Style::default().fg(theme::ACCENT_INDIGO)),
                Span::styled(
                    "◈",
                    Style::default().fg(agent_col).add_modifier(Modifier::BOLD),
                ),
                Span::styled("╮", Style::default().fg(theme::ACCENT_INDIGO)),
                Span::styled(
                    format!(" {s_right}  "),
                    Style::default().fg(theme::ACCENT_VIOLET),
                ),
            ];
            let bot = vec![
                Span::styled("  ╰─◌", Style::default().fg(theme::ACCENT_INDIGO)),
                Span::styled(
                    core,
                    Style::default().fg(agent_col).add_modifier(Modifier::BOLD),
                ),
                Span::styled("◌─╯  ", Style::default().fg(theme::ACCENT_INDIGO)),
            ];
            let mut l1 = vec![
                Span::styled(
                    "listening",
                    Style::default()
                        .fg(theme::ACCENT_INDIGO)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(" · ", theme::muted_style()),
                Span::styled(
                    agent_id.to_string(),
                    Style::default().fg(agent_col).add_modifier(Modifier::BOLD),
                ),
            ];
            if let Some(m) = &model_display {
                l1.push(Span::styled(" · ", theme::muted_style()));
                l1.push(Span::styled(m.clone(), theme::secondary_style()));
            }
            let l2 = vec![Span::styled(
                "Enter send · Alt+Enter newline · @ files · / commands",
                theme::muted_style(),
            )];
            (top, bot, l1, l2)
        }
        SessionStatus::Idle => {
            let blink = app.tick % 110 >= 106;
            let breath = ((app.tick / 16) as usize) % 3;
            let (s_left, s_right, core) = if blink {
                ("·", "·", "─")
            } else {
                match breath {
                    0 => ("·", "·", "◉"),
                    1 => ("✧", " ", "◎"),
                    _ => (" ", "✧", "◉"),
                }
            };
            let top = vec![
                Span::styled(
                    format!("  {s_left} "),
                    Style::default().fg(theme::ACCENT_VIOLET),
                ),
                Span::styled("╭", Style::default().fg(theme::BORDER_NORMAL)),
                Span::styled(
                    "◈",
                    Style::default().fg(agent_col).add_modifier(Modifier::BOLD),
                ),
                Span::styled("╮", Style::default().fg(theme::BORDER_NORMAL)),
                Span::styled(
                    format!(" {s_right}  "),
                    Style::default().fg(theme::ACCENT_INDIGO),
                ),
            ];
            let bot = vec![
                Span::styled("  ╰─◌", Style::default().fg(theme::BORDER_NORMAL)),
                Span::styled(core, Style::default().fg(agent_col)),
                Span::styled("◌─╯  ", Style::default().fg(theme::BORDER_NORMAL)),
            ];
            let mut l1 = vec![
                Span::styled("ready", Style::default().fg(theme::ACCENT_GREEN)),
                Span::styled(" · ", theme::muted_style()),
                Span::styled(
                    agent_id.to_string(),
                    Style::default().fg(agent_col).add_modifier(Modifier::BOLD),
                ),
            ];
            if let Some(m) = &model_display {
                l1.push(Span::styled(" · ", theme::muted_style()));
                l1.push(Span::styled(m.clone(), theme::secondary_style()));
            }
            let l2 = vec![Span::styled(
                "Ctrl+A agent · /model switch model · Ctrl+K palette",
                theme::muted_style(),
            )];
            (top, bot, l1, l2)
        }
    };

    let mut line1 = top_art;
    line1.extend(line1_right);

    let mut line2 = bot_art;
    line2.extend(line2_right);

    let widget = Paragraph::new(vec![Line::from(line1), Line::from(line2)])
        .style(Style::default().bg(theme::BG_SURFACE));
    frame.render_widget(widget, area);
}

fn running_art(frame_idx: usize, agent_col: Color) -> (Vec<Span<'static>>, Vec<Span<'static>>) {
    let ring = Style::default().fg(theme::ACCENT_INDIGO);
    let core_style = Style::default().fg(agent_col).add_modifier(Modifier::BOLD);
    let spark_a = Style::default().fg(theme::ACCENT_AMBER);
    let spark_b = Style::default().fg(theme::ACCENT_VIOLET);

    match frame_idx {
        0 => (
            vec![
                Span::styled("  ✦ ", spark_a),
                Span::styled("╭", ring),
                Span::styled("◈", core_style),
                Span::styled("╮   ", ring),
            ],
            vec![
                Span::styled("  ╰◌", ring),
                Span::styled("◉", core_style),
                Span::styled("◌╯ ", ring),
                Span::styled("✧ ", spark_b),
            ],
        ),
        1 => (
            vec![
                Span::raw("    "),
                Span::styled("╭", ring),
                Span::styled("◈", core_style),
                Span::styled("╮ ", ring),
                Span::styled("✦ ", spark_a),
            ],
            vec![
                Span::styled("  ✧ ", spark_b),
                Span::styled("╰◌", ring),
                Span::styled("◎", core_style),
                Span::styled("◌╯  ", ring),
            ],
        ),
        2 => (
            vec![
                Span::styled("  · ", spark_b),
                Span::styled("╭", ring),
                Span::styled("◉", core_style),
                Span::styled("╮ ", ring),
                Span::styled("✧ ", spark_a),
            ],
            vec![
                Span::styled("  ╰◌", ring),
                Span::styled("◈", core_style),
                Span::styled("◌╯ ", ring),
                Span::styled("✦ ", spark_a),
            ],
        ),
        3 => (
            vec![
                Span::styled("  ✧ ", spark_b),
                Span::styled("╭", ring),
                Span::styled("◈", core_style),
                Span::styled("╮ ", ring),
                Span::styled("· ", spark_a),
            ],
            vec![
                Span::styled("  ✦ ", spark_a),
                Span::styled("╰◌", ring),
                Span::styled("◉", core_style),
                Span::styled("◌╯  ", ring),
            ],
        ),
        4 => (
            vec![
                Span::styled("  ✦ ", spark_a),
                Span::styled("╭", ring),
                Span::styled("◎", core_style),
                Span::styled("╮   ", ring),
            ],
            vec![
                Span::styled("  ╰◌", ring),
                Span::styled("◈", core_style),
                Span::styled("◌╯ ", ring),
                Span::styled("· ", spark_b),
            ],
        ),
        _ => (
            vec![
                Span::raw("    "),
                Span::styled("╭", ring),
                Span::styled("◈", core_style),
                Span::styled("╮ ", ring),
                Span::styled("✧ ", spark_b),
            ],
            vec![
                Span::styled("  · ", spark_a),
                Span::styled("╰◌", ring),
                Span::styled("◉", core_style),
                Span::styled("◌╯  ", ring),
            ],
        ),
    }
}

fn format_elapsed(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else {
        let mins = secs / 60;
        let rem = secs % 60;
        format!("{mins}m {rem:02}s")
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let first_line = s.lines().next().unwrap_or("").trim();
    if first_line.chars().count() <= max_chars {
        first_line.to_string()
    } else {
        let mut out: String = first_line
            .chars()
            .take(max_chars.saturating_sub(1))
            .collect();
        out.push('…');
        out
    }
}
