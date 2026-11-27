use ratatui::style::{Color, Modifier, Style};

pub const BG_SURFACE: Color = Color::Rgb(18, 20, 26);
pub const BG_PANEL: Color = Color::Rgb(24, 27, 36);
pub const BG_HIGHLIGHT: Color = Color::Rgb(38, 44, 58);

pub const FG_PRIMARY: Color = Color::Rgb(230, 234, 242);
pub const FG_SECONDARY: Color = Color::Rgb(152, 162, 182);
pub const FG_MUTED: Color = Color::Rgb(96, 105, 124);

pub const ACCENT_CYAN: Color = Color::Rgb(86, 204, 242);
pub const ACCENT_VIOLET: Color = Color::Rgb(167, 139, 250);
pub const ACCENT_GREEN: Color = Color::Rgb(74, 222, 128);
pub const ACCENT_AMBER: Color = Color::Rgb(251, 191, 36);
pub const ACCENT_RED: Color = Color::Rgb(248, 113, 113);
pub const ACCENT_BLUE: Color = Color::Rgb(96, 165, 250);

pub const BORDER_NORMAL: Color = Color::Rgb(52, 58, 74);
pub const BORDER_FOCUSED: Color = ACCENT_CYAN;

pub fn agent_color(agent_id: &str) -> Color {
    match agent_id {
        "claude" => Color::Rgb(234, 155, 105),
        "codex" => ACCENT_GREEN,
        "cursor" => ACCENT_BLUE,
        "grok" => ACCENT_VIOLET,
        "agy" => ACCENT_CYAN,
        "opencode" => ACCENT_AMBER,
        "pi" => Color::Rgb(244, 114, 182),
        _ => ACCENT_CYAN,
    }
}

pub fn border_style(focused: bool) -> Style {
    if focused {
        Style::default().fg(BORDER_FOCUSED)
    } else {
        Style::default().fg(BORDER_NORMAL)
    }
}

pub fn title_style() -> Style {
    Style::default()
        .fg(ACCENT_CYAN)
        .add_modifier(Modifier::BOLD)
}

pub fn muted_style() -> Style {
    Style::default().fg(FG_MUTED)
}

pub fn secondary_style() -> Style {
    Style::default().fg(FG_SECONDARY)
}
