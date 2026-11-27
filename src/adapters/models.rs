use std::path::Path;
use std::time::Duration;
use tokio::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelOption {
    pub id: String,
    pub label: String,
    pub is_default: bool,
}

impl ModelOption {
    pub fn reset_default() -> Self {
        Self {
            id: String::new(),
            label: "Reset to provider default".to_string(),
            is_default: true,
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
    let fut = Command::new(binary).args(args).output();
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
            id: "opus".into(),
            label: "Claude Opus (latest alias)".into(),
            is_default: false,
        },
        ModelOption {
            id: "sonnet".into(),
            label: "Claude Sonnet (latest alias)".into(),
            is_default: false,
        },
        ModelOption {
            id: "haiku".into(),
            label: "Claude Haiku (fast alias)".into(),
            is_default: false,
        },
        ModelOption {
            id: "fable".into(),
            label: "Claude Fable (latest alias)".into(),
            is_default: false,
        },
        ModelOption {
            id: "opus[1m]".into(),
            label: "Claude Opus (1M context)".into(),
            is_default: false,
        },
        ModelOption {
            id: "sonnet[1m]".into(),
            label: "Claude Sonnet (1M context)".into(),
            is_default: false,
        },
    ]
}

fn codex_builtin_models() -> Vec<ModelOption> {
    vec![
        ModelOption {
            id: "gpt-5.3-codex".into(),
            label: "GPT-5.3 Codex".into(),
            is_default: false,
        },
        ModelOption {
            id: "gpt-5.2-codex".into(),
            label: "GPT-5.2 Codex".into(),
            is_default: false,
        },
        ModelOption {
            id: "gpt-5.1-codex".into(),
            label: "GPT-5.1 Codex".into(),
            is_default: false,
        },
        ModelOption {
            id: "gpt-5".into(),
            label: "GPT-5".into(),
            is_default: false,
        },
        ModelOption {
            id: "o3".into(),
            label: "OpenAI o3".into(),
            is_default: false,
        },
        ModelOption {
            id: "o4-mini".into(),
            label: "OpenAI o4-mini".into(),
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
            out.push(ModelOption {
                id: id.to_string(),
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
            if !id.is_empty() {
                out.push(ModelOption {
                    id: id.to_string(),
                    label: label.trim().to_string(),
                    is_default: false,
                });
            }
        } else if !trimmed.contains(' ') {
            out.push(ModelOption {
                id: trimmed.to_string(),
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
    fn parses_cursor_models_output() {
        let raw = "Available models\n\nauto - Auto (default)\ngpt-5.3-codex - Codex 5.3\n";
        let models = parse_cursor_models(raw);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "auto");
        assert!(models[0].is_default);
        assert_eq!(models[1].id, "gpt-5.3-codex");
    }

    #[test]
    fn parses_grok_models_output() {
        let raw = "You are logged in with grok.com.\n\nAvailable models:\n  - grok-4.7\n  * grok-4.7-build-fast (default)\n";
        let models = parse_grok_models(raw);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "grok-4.7");
        assert_eq!(models[1].id, "grok-4.7-build-fast");
        assert!(models[1].is_default);
    }

    #[test]
    fn parses_agy_models_output() {
        let raw = "Fetching available models...\ngemini-4-hydrogen-high\tGemini 4 Hydrogen (High)\nclaude-sonnet-4-6\tClaude Sonnet 4.6\n";
        let models = parse_agy_models(raw);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "gemini-4-hydrogen-high");
        assert_eq!(models[0].label, "Gemini 4 Hydrogen (High)");
    }

    #[test]
    fn parses_opencode_models_output() {
        let raw = "opencode/beam-free\nopencode/big-pickle\n";
        let models = parse_opencode_models(raw);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "opencode/beam-free");
    }

    #[test]
    fn parses_pi_models_output() {
        let raw = "provider  model                    context  max-out  thinking  images\nnvidia    google/gemma-3-12b-it    131.1K   16.4K    no        yes\n";
        let models = parse_pi_models(raw);
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "nvidia/google/gemma-3-12b-it");
        assert_eq!(models[0].label, "ctx 131.1K");
    }
}
