use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::process::Command;

use crate::adapters::acp::AcpAdapter;
use crate::adapters::agy::AgyAdapter;
use crate::adapters::claude::ClaudeAdapter;
use crate::adapters::codex::CodexAdapter;
use crate::adapters::cursor::CursorAdapter;
use crate::adapters::custom::CustomAdapter;
use crate::adapters::grok::GrokAdapter;
use crate::adapters::opencode::OpenCodeAdapter;
use crate::adapters::pi::PiAdapter;
use crate::adapters::{AdapterRegistry, AgentAdapter, AgentInfo};
use crate::config::Config;

struct BuiltinSpec {
    id: &'static str,
    name: &'static str,
    binaries: &'static [&'static str],
    provider_hint: &'static str,
}

const BUILTINS: &[BuiltinSpec] = &[
    BuiltinSpec {
        id: "claude",
        name: "Claude Code",
        binaries: &["claude"],
        provider_hint: "Anthropic subscription",
    },
    BuiltinSpec {
        id: "codex",
        name: "Codex (ChatGPT)",
        binaries: &["codex"],
        provider_hint: "OpenAI / ChatGPT subscription",
    },
    BuiltinSpec {
        id: "cursor",
        name: "Cursor Agent",
        binaries: &["cursor-agent"],
        provider_hint: "Cursor subscription",
    },
    BuiltinSpec {
        id: "grok",
        name: "Grok Build",
        binaries: &["grok"],
        provider_hint: "xAI / Grok subscription",
    },
    BuiltinSpec {
        id: "agy",
        name: "Antigravity (agy)",
        binaries: &["agy"],
        provider_hint: "Antigravity subscription",
    },
    BuiltinSpec {
        id: "opencode",
        name: "OpenCode",
        binaries: &["opencode"],
        provider_hint: "OpenCode providers",
    },
    BuiltinSpec {
        id: "pi",
        name: "Pi",
        binaries: &["pi"],
        provider_hint: "Pi providers",
    },
];

pub async fn discover_agents(config: &Config) -> AdapterRegistry {
    let mut handles = Vec::new();

    for spec in BUILTINS {
        let override_bin = config
            .agent_overrides
            .get(spec.id)
            .and_then(|o| o.binary.clone());
        handles.push(tokio::spawn(async move {
            let bin_path = find_binary(override_bin.as_deref(), spec.binaries);
            let available = bin_path.is_some();
            let version = match &bin_path {
                Some(p) => probe_version(p).await,
                None => None,
            };
            let info = AgentInfo {
                id: spec.id.to_string(),
                name: spec.name.to_string(),
                binary_path: bin_path.unwrap_or_else(|| PathBuf::from(spec.binaries[0])),
                version,
                provider_hint: spec.provider_hint.to_string(),
                available,
            };
            build_builtin(spec.id, info)
        }));
    }

    for acp_cfg in config.acp_agents.clone() {
        handles.push(tokio::spawn(async move {
            let bin_path = which::which(&acp_cfg.binary).ok();
            let available = bin_path.is_some();
            let version = match &bin_path {
                Some(p) => probe_version(p).await,
                None => None,
            };
            let info = AgentInfo {
                id: acp_cfg.id.clone(),
                name: acp_cfg.name.clone(),
                binary_path: bin_path.unwrap_or_else(|| PathBuf::from(&acp_cfg.binary)),
                version,
                provider_hint: "ACP stdio agent".to_string(),
                available,
            };
            Arc::new(AcpAdapter::new(info, acp_cfg.args, acp_cfg.env)) as Arc<dyn AgentAdapter>
        }));
    }

    for custom_cfg in config.custom_agents.clone() {
        handles.push(tokio::spawn(async move {
            let bin_path = which::which(&custom_cfg.binary).ok();
            let available = bin_path.is_some();
            let version = match &bin_path {
                Some(p) => probe_version(p).await,
                None => None,
            };
            let info = AgentInfo {
                id: custom_cfg.id.clone(),
                name: custom_cfg.name.clone(),
                binary_path: bin_path.unwrap_or_else(|| PathBuf::from(&custom_cfg.binary)),
                version,
                provider_hint: "Custom CLI agent".to_string(),
                available,
            };
            Arc::new(CustomAdapter::new(info, custom_cfg)) as Arc<dyn AgentAdapter>
        }));
    }

    let mut adapters = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(adapter) = h.await {
            adapters.push(adapter);
        }
    }

    AdapterRegistry::new(adapters)
}

fn build_builtin(id: &str, info: AgentInfo) -> Arc<dyn AgentAdapter> {
    match id {
        "claude" => Arc::new(ClaudeAdapter::new(info)),
        "codex" => Arc::new(CodexAdapter::new(info)),
        "cursor" => Arc::new(CursorAdapter::new(info)),
        "grok" => Arc::new(GrokAdapter::new(info)),
        "agy" => Arc::new(AgyAdapter::new(info)),
        "opencode" => Arc::new(OpenCodeAdapter::new(info)),
        "pi" => Arc::new(PiAdapter::new(info)),
        _ => unreachable!("unknown builtin adapter {id}"),
    }
}

fn find_binary(override_bin: Option<&str>, candidates: &[&str]) -> Option<PathBuf> {
    if let Some(bin) = override_bin {
        return which::which(bin).ok();
    }
    for cand in candidates {
        if let Ok(p) = which::which(cand) {
            return Some(p);
        }
    }
    None
}

async fn probe_version(path: &Path) -> Option<String> {
    let fut = Command::new(path)
        .arg("--version")
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(Duration::from_millis(1200), fut)
        .await
        .ok()?
        .ok()?;
    let raw = if !output.stdout.is_empty() {
        String::from_utf8_lossy(&output.stdout).to_string()
    } else {
        String::from_utf8_lossy(&output.stderr).to_string()
    };
    let line = raw
        .lines()
        .find(|l| !l.trim().is_empty())
        .map(|l| l.trim().to_string())?;
    Some(line.chars().take(48).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn discovery_registers_all_builtins() {
        let cfg = Config::default();
        let registry = discover_agents(&cfg).await;
        assert_eq!(registry.all().len(), BUILTINS.len());
        assert!(registry.get("claude").is_some());
        assert!(registry.get("codex").is_some());
        assert!(registry.get("cursor").is_some());
        assert!(registry.get("grok").is_some());
        assert!(registry.get("agy").is_some());
        assert!(registry.get("opencode").is_some());
        assert!(registry.get("pi").is_some());
    }
}
