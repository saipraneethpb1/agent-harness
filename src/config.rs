use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::core::event::PermissionMode;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Config {
    #[serde(default)]
    pub default_agent: Option<String>,
    #[serde(default)]
    pub default_model: Option<String>,
    #[serde(default)]
    pub default_mode: Option<PermissionMode>,
    #[serde(default)]
    pub agent_priority: Vec<String>,
    #[serde(default)]
    pub custom_agents: Vec<CustomAgentConfig>,
    #[serde(default)]
    pub acp_agents: Vec<AcpAgentConfig>,
    #[serde(default)]
    pub agent_overrides: HashMap<String, AgentOverride>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AgentOverride {
    pub binary: Option<String>,
    pub model: Option<String>,
    #[serde(default)]
    pub extra_args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomAgentConfig {
    pub id: String,
    pub name: String,
    pub binary: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub prompt_arg: Option<String>,
    #[serde(default)]
    pub pass_prompt_via_stdin: bool,
    #[serde(default)]
    pub env: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcpAgentConfig {
    pub id: String,
    pub name: String,
    pub binary: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
}

impl Config {
    pub fn config_dir() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("opgyre")
    }

    pub fn data_dir() -> PathBuf {
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("opgyre")
    }

    pub fn db_path() -> PathBuf {
        Self::data_dir().join("opgyre.db")
    }

    pub fn load(cwd: &Path) -> Result<Self> {
        let mut cfg = Self::default();

        let global_path = Self::config_dir().join("config.toml");
        if let Some(parsed) = Self::read(&global_path)? {
            cfg.merge(parsed);
        }

        let local_path = cwd.join(".opgyre.toml");
        if let Some(parsed) = Self::read(&local_path)? {
            cfg.merge(parsed);
        }

        if cfg.agent_priority.is_empty() {
            cfg.agent_priority = vec![
                "claude".into(),
                "codex".into(),
                "cursor".into(),
                "grok".into(),
                "agy".into(),
                "opencode".into(),
                "pi".into(),
            ];
        }

        Ok(cfg)
    }

    fn read(path: &Path) -> Result<Option<Self>> {
        if !path.exists() {
            return Ok(None);
        }
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read config {}", path.display()))?;
        let parsed = toml::from_str(&raw)
            .with_context(|| format!("failed to parse config {}", path.display()))?;
        Ok(Some(parsed))
    }

    fn merge(&mut self, other: Config) {
        if other.default_agent.is_some() {
            self.default_agent = other.default_agent;
        }
        if other.default_model.is_some() {
            self.default_model = other.default_model;
        }
        if other.default_mode.is_some() {
            self.default_mode = other.default_mode;
        }
        if !other.agent_priority.is_empty() {
            self.agent_priority = other.agent_priority;
        }
        for agent in other.custom_agents {
            if let Some(existing) = self
                .custom_agents
                .iter_mut()
                .find(|existing| existing.id == agent.id)
            {
                *existing = agent;
            } else {
                self.custom_agents.push(agent);
            }
        }
        for agent in other.acp_agents {
            if let Some(existing) = self
                .acp_agents
                .iter_mut()
                .find(|existing| existing.id == agent.id)
            {
                *existing = agent;
            } else {
                self.acp_agents.push(agent);
            }
        }
        self.agent_overrides.extend(other.agent_overrides);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_config_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "default_mode = 42").unwrap();

        let err = Config::read(&path).unwrap_err();
        assert!(err.to_string().contains("failed to parse config"));
    }

    #[test]
    fn local_agent_definitions_replace_global_definitions() {
        let agent = |name: &str| CustomAgentConfig {
            id: "local".into(),
            name: name.into(),
            binary: "agent".into(),
            args: Vec::new(),
            prompt_arg: None,
            pass_prompt_via_stdin: false,
            env: HashMap::new(),
        };
        let mut global = Config {
            custom_agents: vec![agent("Global")],
            ..Config::default()
        };
        let local = Config {
            custom_agents: vec![agent("Local")],
            ..Config::default()
        };

        global.merge(local);

        assert_eq!(global.custom_agents.len(), 1);
        assert_eq!(global.custom_agents[0].name, "Local");
    }
}
