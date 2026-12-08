use ratatui::style::{Color, Modifier, Style};

pub const BG_SURFACE: Color = Color::Rgb(13, 15, 20);
pub const BG_PANEL: Color = Color::Rgb(20, 23, 32);
pub const BG_ELEVATED: Color = Color::Rgb(25, 29, 42);
pub const BG_HIGHLIGHT: Color = Color::Rgb(30, 34, 48);

pub const FG_PRIMARY: Color = Color::Rgb(236, 239, 248);
pub const FG_SECONDARY: Color = Color::Rgb(148, 156, 178);
pub const FG_MUTED: Color = Color::Rgb(132, 142, 162);

pub const ACCENT_INDIGO: Color = Color::Rgb(129, 140, 248);
pub const ACCENT_VIOLET: Color = Color::Rgb(167, 139, 250);
pub const ACCENT_GREEN: Color = Color::Rgb(52, 211, 153);
pub const ACCENT_AMBER: Color = Color::Rgb(245, 158, 11);
pub const ACCENT_RED: Color = Color::Rgb(248, 113, 113);
pub const ACCENT_BLUE: Color = Color::Rgb(96, 165, 250);
pub const ACCENT_TEAL: Color = Color::Rgb(45, 212, 191);

pub const BORDER_NORMAL: Color = Color::Rgb(42, 47, 66);
pub const BORDER_FOCUSED: Color = ACCENT_INDIGO;

pub fn agent_color(agent_id: &str) -> Color {
    match agent_id {
        "claude" => Color::Rgb(224, 142, 109),
        "codex" => ACCENT_GREEN,
        "cursor" => ACCENT_BLUE,
        "grok" => ACCENT_VIOLET,
        "agy" => ACCENT_TEAL,
        "opencode" => Color::Rgb(251, 191, 36),
        "pi" => Color::Rgb(244, 114, 182),
        _ => {
            // Stable pastel accents for configured providers, including across restarts.
            let hash = agent_id.bytes().fold(2166136261u32, |hash, byte| {
                (hash ^ u32::from(byte)).wrapping_mul(16777619)
            });
            Color::Rgb(
                128 + (hash as u8 >> 1),
                128 + ((hash >> 8) as u8 >> 1),
                128 + ((hash >> 16) as u8 >> 1),
            )
        }
    }
}

pub fn border_style(focused: bool) -> Style {
    if focused {
        Style::default().fg(BORDER_FOCUSED)
    } else {
        Style::default().fg(BORDER_NORMAL)
    }
}

pub fn title_style(focused: bool) -> Style {
    if focused {
        Style::default()
            .fg(ACCENT_INDIGO)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
            .fg(FG_SECONDARY)
            .add_modifier(Modifier::BOLD)
    }
}

pub fn modal_title_style() -> Style {
    Style::default()
        .fg(ACCENT_INDIGO)
        .add_modifier(Modifier::BOLD)
}

pub fn muted_style() -> Style {
    Style::default().fg(FG_MUTED)
}

pub fn secondary_style() -> Style {
    Style::default().fg(FG_SECONDARY)
}
