use std::path::Path;
use std::time::Duration;
use tokio::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelOption {
    pub id: String,
    pub display_name: String,
    pub label: String,
    pub is_default: bool,
}

impl ModelOption {
    pub fn reset_default() -> Self {
        Self {
            id: String::new(),
            display_name: "Provider default".to_string(),
            label: "Reset to provider default".to_string(),
            is_default: true,
        }
    }
}

pub fn format_model_display(id: &str) -> String {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return "Provider default".to_string();
    }

    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "opus" | "claude-opus-5-5" => return "Opus 5.5".to_string(),
        "opus[1m]" | "claude-opus-5-5[1m]" => return "Opus 5.5 (1M)".to_string(),
        "sonnet" | "claude-sonnet-5" => return "Sonnet 5".to_string(),
        "sonnet[1m]" | "claude-sonnet-5[1m]" => return "Sonnet 5 (1M)".to_string(),
        "fable" | "claude-fable-5" => return "Fable 5".to_string(),
        "haiku" | "claude-haiku-4-5" => return "Haiku 4.5".to_string(),
        "claude-opus-5" => return "Opus 5".to_string(),
        "claude-opus-4-6" => return "Opus 4.6".to_string(),
        "claude-sonnet-4-6" => return "Sonnet 4.6".to_string(),
        "claude-sonnet-4-5" => return "Sonnet 4.5".to_string(),
        "claude-opus-4-5" => return "Opus 4.5".to_string(),
        "gpt-5.6-sol" => return "GPT-5.6 Sol".to_string(),
        "gpt-5.6-luna" => return "GPT-5.6 Luna".to_string(),
        "gpt-5.3-codex" => return "Codex 5.3".to_string(),
        "gpt-5.2-codex" => return "Codex 5.2".to_string(),
        "gpt-5.1-codex" => return "Codex 5.1".to_string(),
        "gpt-5.2" => return "GPT-5.2".to_string(),
        "gpt-5" => return "GPT-5".to_string(),
        "o3" => return "OpenAI o3".to_string(),
        "o4-mini" => return "OpenAI o4-mini".to_string(),
        "auto" => return "Auto".to_string(),
        _ => {}
    }

    if let Some(rest) = lower.strip_prefix("claude-")
        && let Some(formatted) = format_claude_family(rest)
    {
        return formatted;
    }

    if let Some(rest) = lower.strip_prefix("grok-") {
        let parts: Vec<String> = rest.split('-').map(title_token).collect();
        return format!("Grok {}", parts.join(" "));
    }

    if let Some(rest) = lower.strip_prefix("gemini-") {
        let parts: Vec<String> = rest.split('-').map(title_token).collect();
        return format!("Gemini {}", parts.join(" "));
    }

    if let Some(rest) = lower.strip_prefix("gpt-") {
        let mut iter = rest.split('-');
        if let Some(ver) = iter.next() {
            let tail: Vec<String> = iter.map(title_token).collect();
            if tail.len() == 1 && tail[0].eq_ignore_ascii_case("codex") {
                return format!("Codex {ver}");
            }
            if tail.is_empty() {
                return format!("GPT-{ver}");
            }
            return format!("GPT-{ver} {}", tail.join(" "));
        }
    }

    if let Some((_, model_part)) = trimmed.rsplit_once('/') {
        let candidate = format_model_display(model_part);
        if candidate != model_part {
            return candidate;
        }
        return model_part.to_string();
    }

    trimmed.to_string()
}

fn format_claude_family(rest: &str) -> Option<String> {
    let (base, suffix) = if let Some(stripped) = rest.strip_suffix("[1m]") {
        (stripped, " (1M)")
    } else {
        (rest, "")
    };

    let mut parts: Vec<&str> = base.split('-').collect();
    if parts
        .last()
        .is_some_and(|p| p.len() == 8 && p.chars().all(|c| c.is_ascii_digit()))
    {
        parts.pop();
    }
    if parts.is_empty() {
        return None;
    }

    let family = title_token(parts[0]);
    let version_parts: Vec<&str> = parts[1..]
        .iter()
        .copied()
        .take_while(|p| p.chars().all(|c| c.is_ascii_digit()))
        .collect();
    let tail_parts: Vec<String> = parts[1 + version_parts.len()..]
        .iter()
        .map(|p| title_token(p))
        .collect();

    let mut out = family;
    if !version_parts.is_empty() {
        out.push(' ');
        out.push_str(&version_parts.join("."));
    }
    if !tail_parts.is_empty() {
        out.push(' ');
        out.push_str(&tail_parts.join(" "));
    }
    out.push_str(suffix);
    Some(out)
}

fn title_token(token: &str) -> String {
    let mut chars = token.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => {
            let mut s = first.to_uppercase().to_string();
            s.push_str(chars.as_str());
            s
        }
    }
}

pub async fn fetch_models_for_agent(agent_id: &str, binary: &Path) -> Vec<ModelOption> {
    let mut models = match agent_id {
        "cursor" => run_and_parse(binary, &["models"], parse_cursor_models).await,
        "grok" => run_and_parse(binary, &["models"], parse_grok_models).await,
        "agy" => run_and_parse(binary, &["models"], parse_agy_models).await,
        "opencode" => run_and_parse(binary, &["models"], parse_opencode_models).await,
        "pi" => run_and_parse(binary, &["--list-models"], parse_pi_models).await,
        "claude" => claude_builtin_models(),
        "codex" => codex_builtin_models(),
        _ => Vec::new(),
    };

    if models.is_empty() {
        models = fallback_models(agent_id);
    }

    let mut result = Vec::with_capacity(models.len() + 1);
    result.push(ModelOption::reset_default());
    result.extend(models);
    result
}

async fn run_and_parse<F>(binary: &Path, args: &[&str], parser: F) -> Vec<ModelOption>
where
    F: Fn(&str) -> Vec<ModelOption>,
{
    let fut = Command::new(binary).args(args).kill_on_drop(true).output();
    let Ok(Ok(output)) = tokio::time::timeout(Duration::from_secs(6), fut).await else {
        return Vec::new();
    };
    let combined = if !output.stdout.is_empty() {
        String::from_utf8_lossy(&output.stdout).to_string()
    } else {
        String::from_utf8_lossy(&output.stderr).to_string()
    };
    let cleaned = strip_ansi(&combined);
    parser(&cleaned)
}

fn claude_builtin_models() -> Vec<ModelOption> {
    vec![
        ModelOption {
            id: "claude-opus-5-5".into(),
            display_name: "Opus 5.5".into(),
            label: "Claude Opus 5.5 · flagship".into(),
            is_default: false,
        },
        ModelOption {
            id: "claude-sonnet-5".into(),
            display_name: "Sonnet 5".into(),
            label: "Claude Sonnet 5 · balanced".into(),
            is_default: false,
        },
        ModelOption {
            id: "claude-fable-5".into(),
            display_name: "Fable 5".into(),
            label: "Claude Fable 5 · reasoning".into(),
            is_default: false,
        },
        ModelOption {
            id: "claude-opus-5".into(),
            display_name: "Opus 5".into(),
            label: "Claude Opus 5".into(),
            is_default: false,
        },
        ModelOption {
            id: "claude-opus-4-6".into(),
            display_name: "Opus 4.6".into(),
            label: "Claude Opus 4.6".into(),
            is_default: false,
        },
        ModelOption {
            id: "claude-sonnet-4-6".into(),
            display_name: "Sonnet 4.6".into(),
            label: "Claude Sonnet 4.6".into(),
            is_default: false,
        },
        ModelOption {
            id: "claude-haiku-4-5".into(),
            display_name: "Haiku 4.5".into(),
            label: "Claude Haiku 4.5 · fast".into(),
            is_default: false,
        },
        ModelOption {
            id: "opus".into(),
            display_name: "Opus 5.5 (alias)".into(),
            label: "Latest Opus alias → Opus 5.5".into(),
            is_default: false,
        },
        ModelOption {
            id: "sonnet".into(),
            display_name: "Sonnet 5 (alias)".into(),
            label: "Latest Sonnet alias → Sonnet 5".into(),
            is_default: false,
        },
        ModelOption {
            id: "haiku".into(),
            display_name: "Haiku 4.5 (alias)".into(),
            label: "Latest Haiku alias → Haiku 4.5".into(),
            is_default: false,
        },
    ]
}

fn codex_builtin_models() -> Vec<ModelOption> {
    vec![
        ModelOption {
            id: "gpt-5.6-sol".into(),
            display_name: "GPT-5.6 Sol".into(),
            label: "OpenAI GPT-5.6 Sol".into(),
            is_default: false,
        },
        ModelOption {
            id: "gpt-5.6-luna".into(),
            display_name: "GPT-5.6 Luna".into(),
            label: "OpenAI GPT-5.6 Luna".into(),
            is_default: false,
        },
        ModelOption {
            id: "gpt-5.3-codex".into(),
            display_name: "Codex 5.3".into(),
            label: "GPT-5.3 Codex".into(),
            is_default: false,
        },
        ModelOption {
            id: "gpt-5.2-codex".into(),
            display_name: "Codex 5.2".into(),
            label: "GPT-5.2 Codex".into(),
            is_default: false,
        },
        ModelOption {
            id: "gpt-5.2".into(),
            display_name: "GPT-5.2".into(),
            label: "OpenAI GPT-5.2".into(),
            is_default: false,
        },
        ModelOption {
            id: "o3".into(),
            display_name: "OpenAI o3".into(),
            label: "OpenAI o3 · reasoning".into(),
            is_default: false,
        },
        ModelOption {
            id: "o4-mini".into(),
            display_name: "OpenAI o4-mini".into(),
            label: "OpenAI o4-mini · fast reasoning".into(),
            is_default: false,
        },
    ]
}

fn fallback_models(agent_id: &str) -> Vec<ModelOption> {
    match agent_id {
        "claude" => claude_builtin_models(),
        "codex" => codex_builtin_models(),
        _ => Vec::new(),
    }
}

pub fn parse_cursor_models(raw: &str) -> Vec<ModelOption> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("available models")
            || trimmed.starts_with("Tip:")
        {
            continue;
        }
        if let Some((id, label)) = trimmed.split_once(" - ") {
            let id = id.trim();
            if id.is_empty() || id.contains(' ') {
                continue;
            }
            let clean_label = label.trim().replace('\u{200b}', "");
            let is_default = clean_label.contains("(default)") || clean_label.contains("(current)");
            let stripped = clean_label
                .replace("(default)", "")
                .replace("(current)", "")
                .trim()
                .to_string();
            let display_name = if stripped.is_empty() {
                format_model_display(id)
            } else {
                stripped
            };
            out.push(ModelOption {
                id: id.to_string(),
                display_name,
                label: clean_label,
                is_default,
            });
        }
    }
    out
}

pub fn parse_grok_models(raw: &str) -> Vec<ModelOption> {
    let mut out = Vec::new();
    let mut in_section = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.eq_ignore_ascii_case("available models:") {
            in_section = true;
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            let is_default = trimmed.starts_with('*') || rest.contains("(default)");
            let id = rest.split_whitespace().next().unwrap_or("").trim();
            if !id.is_empty() {
                let label = if is_default {
                    "default".to_string()
                } else {
                    String::new()
                };
                out.push(ModelOption {
                    id: id.to_string(),
                    display_name: format_model_display(id),
                    label,
                    is_default,
                });
            }
        }
    }
    out
}

pub fn parse_agy_models(raw: &str) -> Vec<ModelOption> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("Fetching") {
            continue;
        }
        if let Some((id, label)) = trimmed.split_once('\t') {
            let id = id.trim();
            let label = label.trim();
            if !id.is_empty() {
                let display_name = if label.is_empty() {
                    format_model_display(id)
                } else {
                    label.to_string()
                };
                out.push(ModelOption {
                    id: id.to_string(),
                    display_name,
                    label: label.to_string(),
                    is_default: false,
                });
            }
        } else if !trimmed.contains(' ') {
            out.push(ModelOption {
                id: trimmed.to_string(),
                display_name: format_model_display(trimmed),
                label: String::new(),
                is_default: false,
            });
        }
    }
    out
}

pub fn parse_opencode_models(raw: &str) -> Vec<ModelOption> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.contains(' ') {
            continue;
        }
        out.push(ModelOption {
            id: trimmed.to_string(),
            display_name: format_model_display(trimmed),
            label: String::new(),
            is_default: false,
        });
    }
    out
}

pub fn parse_pi_models(raw: &str) -> Vec<ModelOption> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("provider ")
            || trimmed.starts_with("provider\t")
        {
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.len() >= 2 {
            let provider = parts[0];
            let model = parts[1];
            let id = format!("{provider}/{model}");
            let meta = if parts.len() >= 3 {
                format!("ctx {}", parts[2])
            } else {
                String::new()
            };
            out.push(ModelOption {
                id,
                display_name: format_model_display(model),
                label: meta,
                is_default: false,
            });
        }
    }
    out
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for ch in chars.by_ref() {
                    if ch.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_versioned_model_names() {
        assert_eq!(format_model_display("opus"), "Opus 5.5");
        assert_eq!(format_model_display("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(format_model_display("sonnet"), "Sonnet 5");
        assert_eq!(format_model_display("claude-sonnet-5"), "Sonnet 5");
        assert_eq!(format_model_display("claude-fable-5"), "Fable 5");
        assert_eq!(format_model_display("claude-haiku-4-5"), "Haiku 4.5");
        assert_eq!(
            format_model_display("claude-sonnet-4-6-20251022"),
            "Sonnet 4.6"
        );
        assert_eq!(format_model_display("gpt-5.3-codex"), "Codex 5.3");
        assert_eq!(format_model_display("gpt-5.6-sol"), "GPT-5.6 Sol");
        assert_eq!(format_model_display("grok-4.7"), "Grok 4.7");
    }

    #[test]
    fn parses_cursor_models_output() {
        let raw = "Available models\n\nauto - Auto (default)\ngpt-5.3-codex - Codex 5.3\n";
        let models = parse_cursor_models(raw);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "auto");
        assert_eq!(models[0].display_name, "Auto");
        assert!(models[0].is_default);
        assert_eq!(models[1].id, "gpt-5.3-codex");
        assert_eq!(models[1].display_name, "Codex 5.3");
    }

    #[test]
    fn parses_grok_models_output() {
        let raw = "You are logged in with grok.com.\n\nAvailable models:\n  - grok-4.7\n  * grok-4.7-build-fast (default)\n";
        let models = parse_grok_models(raw);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "grok-4.7");
        assert_eq!(models[0].display_name, "Grok 4.7");
        assert_eq!(models[1].id, "grok-4.7-build-fast");
        assert!(models[1].is_default);
    }

    #[test]
    fn parses_agy_models_output() {
        let raw = "Fetching available models...\ngemini-4-hydrogen-high\tGemini 4 Hydrogen (High)\nclaude-sonnet-4-6\tClaude Sonnet 4.6\n";
        let models = parse_agy_models(raw);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "gemini-4-hydrogen-high");
        assert_eq!(models[0].display_name, "Gemini 4 Hydrogen (High)");
        assert_eq!(models[0].label, "Gemini 4 Hydrogen (High)");
    }

    #[test]
    fn parses_opencode_models_output() {
        let raw = "opencode/beam-free\nopencode/big-pickle\n";
        let models = parse_opencode_models(raw);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "opencode/beam-free");
        assert_eq!(models[0].display_name, "beam-free");
    }

    #[test]
    fn parses_pi_models_output() {
        let raw = "provider  model                    context  max-out  thinking  images\nnvidia    google/gemma-3-12b-it    131.1K   16.4K    no        yes\n";
        let models = parse_pi_models(raw);
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "nvidia/google/gemma-3-12b-it");
        assert_eq!(models[0].display_name, "gemma-3-12b-it");
        assert_eq!(models[0].label, "ctx 131.1K");
    }
}
