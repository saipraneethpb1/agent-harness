use anyhow::Result;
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
        if global_path.exists()
            && let Ok(raw) = std::fs::read_to_string(&global_path)
            && let Ok(parsed) = toml::from_str::<Config>(&raw)
        {
            cfg.merge(parsed);
        }

        let local_path = cwd.join(".opgyre.toml");
        if local_path.exists()
            && let Ok(raw) = std::fs::read_to_string(&local_path)
            && let Ok(parsed) = toml::from_str::<Config>(&raw)
        {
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
        self.custom_agents.extend(other.custom_agents);
        self.acp_agents.extend(other.acp_agents);
        self.agent_overrides.extend(other.agent_overrides);
    }
}
