mod adapters;
mod config;
mod core;
mod tui;
mod workspace;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

use crate::adapters::TurnRequest;
use crate::adapters::discovery::discover_agents;
use crate::adapters::models::fetch_models_for_agent;
use crate::config::Config;
use crate::core::event::{AgentEvent, PermissionMode};
use crate::core::store::Store;
use crate::tui::app::App;
use crate::workspace::worktree::{create_worktree, list_worktrees, remove_worktree};

#[derive(Parser)]
#[command(
    name = "opgyre",
    version,
    about = "Fast terminal-first multi-agent coding harness for local subscriptions"
)]
struct Cli {
    /// Agent ID to start with (e.g., claude, codex, cursor, grok, agy, opencode, pi)
    #[arg(short, long, global = true)]
    agent: Option<String>,

    /// Model override for the selected agent
    #[arg(short, long, global = true)]
    model: Option<String>,

    /// Working directory (defaults to current directory)
    #[arg(short = 'C', long, global = true)]
    cwd: Option<PathBuf>,

    /// Start in a new isolated git worktree
    #[arg(short, long, global = true)]
    worktree: Option<String>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// List all detected local coding agents and their status
    Agents,
    /// List available models for the selected (or default) local agent
    Models,
    /// Run a single non-interactive coding prompt through a local agent
    Run {
        /// Prompt to send to the agent
        prompt: Vec<String>,
        /// Permission mode: auto, accept-edits, plan, default
        #[arg(long, default_value = "auto")]
        mode: String,
    },
    /// Resume a previous opgyre session by ID prefix (or most recent)
    Resume {
        /// Session ID or prefix (optional)
        id: Option<String>,
    },
    /// Manage isolated git worktrees for parallel agent sessions
    Worktree {
        #[command(subcommand)]
        action: WorktreeAction,
    },
}

#[derive(Subcommand)]
enum WorktreeAction {
    List,
    Create { name: String },
    Remove { name: String },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let mut cwd = match cli.cwd {
        Some(p) => p,
        None => std::env::current_dir()?,
    };
    cwd = cwd
        .canonicalize()
        .with_context(|| format!("working directory {} is not accessible", cwd.display()))?;

    let config = Config::load(&cwd)?;

    if let Some(wt_name) = &cli.worktree
        && matches!(
            &cli.command,
            None | Some(Commands::Run { .. }) | Some(Commands::Resume { .. })
        )
    {
        let wt = create_worktree(&cwd, wt_name).await?;
        cwd = wt.path;
    }

    match cli.command {
        Some(Commands::Agents) => {
            let registry = discover_agents(&config).await;
            println!(
                "{:<12} {:<20} {:<10} {:<26} PROVIDER",
                "ID", "NAME", "STATUS", "VERSION"
            );
            println!("{}", "-".repeat(88));
            for adapter in registry.all() {
                let info = adapter.info();
                let status = if info.available { "ready" } else { "missing" };
                let ver = info.version.as_deref().unwrap_or("-");
                println!(
                    "{:<12} {:<20} {:<10} {:<26} {}",
                    info.id, info.name, status, ver, info.provider_hint
                );
            }
            Ok(())
        }
        Some(Commands::Models) => {
            let registry = discover_agents(&config).await;
            let adapter = match cli.agent.as_deref() {
                Some(id) => registry
                    .get(id)
                    .filter(|a| a.info().available)
                    .ok_or_else(|| anyhow::anyhow!("agent '{id}' is not installed on PATH"))?,
                None => registry
                    .default_adapter(config.default_agent.as_deref(), &config.agent_priority)
                    .ok_or_else(|| anyhow::anyhow!("no local coding agents detected on PATH"))?,
            };
            let models = fetch_models_for_agent(adapter.id(), &adapter.info().binary_path).await;
            println!("Models for {} ({}):", adapter.name(), adapter.id());
            for m in models.into_iter().filter(|m| !m.id.is_empty()) {
                if m.label.is_empty() {
                    println!("  {:<24} {}", m.display_name, m.id);
                } else {
                    println!("  {:<24} {:<30} {}", m.display_name, m.id, m.label);
                }
            }
            Ok(())
        }
        Some(Commands::Run { prompt, mode }) => {
            let prompt_str = prompt.join(" ");
            if prompt_str.trim().is_empty() {
                bail!("prompt cannot be empty");
            }
            let registry = discover_agents(&config).await;
            let adapter = match cli.agent.as_deref() {
                Some(id) => registry
                    .get(id)
                    .filter(|a| a.info().available)
                    .ok_or_else(|| anyhow::anyhow!("agent '{id}' is not installed on PATH"))?,
                None => registry
                    .default_adapter(config.default_agent.as_deref(), &config.agent_priority)
                    .ok_or_else(|| anyhow::anyhow!("no local coding agents detected on PATH"))?,
            };

            let perm_mode = PermissionMode::parse(&mode)
                .ok_or_else(|| anyhow::anyhow!("invalid permission mode '{mode}'"))?;
            let override_cfg = config.agent_overrides.get(adapter.id()).cloned();
            let req = TurnRequest {
                prompt: prompt_str,
                cwd,
                model: cli
                    .model
                    .or_else(|| override_cfg.as_ref().and_then(|o| o.model.clone())),
                mode: perm_mode,
                native_session_id: None,
                extra_args: override_cfg
                    .as_ref()
                    .map(|o| o.extra_args.clone())
                    .unwrap_or_default(),
                env: override_cfg.map(|o| o.env).unwrap_or_else(HashMap::new),
            };

            let mut running = adapter.spawn_turn(req);
            let mut stdout = std::io::stdout();
            let mut printed_any = false;
            let mut turn_error = None;
            while let Some(ev) = running.rx.recv().await {
                match ev {
                    AgentEvent::TextDelta(t) => {
                        printed_any = true;
                        write!(stdout, "{t}")?;
                        stdout.flush()?;
                    }
                    AgentEvent::ToolStart {
                        name,
                        input_summary,
                        ..
                    } => {
                        eprintln!("[tool] {name}: {input_summary}");
                    }
                    AgentEvent::Error(e) => {
                        eprintln!("[error] {e}");
                        turn_error = Some(e);
                    }
                    AgentEvent::TurnComplete { final_text, .. } => {
                        if !printed_any && let Some(ft) = final_text {
                            write!(stdout, "{ft}")?;
                        }
                        writeln!(stdout)?;
                        break;
                    }
                    _ => {}
                }
            }
            if let Some(error) = turn_error {
                bail!(error);
            }
            Ok(())
        }
        Some(Commands::Resume { id }) => {
            let store = Store::open(&Config::db_path())?;
            let mut session = if let Some(prefix) = id {
                store.load_session(&prefix)?.ok_or_else(|| {
                    anyhow::anyhow!("no saved session matches ID prefix '{prefix}'")
                })?
            } else {
                let latest = store.list_sessions(1)?;
                match latest.first() {
                    Some(s) => store
                        .load_session(&s.id)?
                        .ok_or_else(|| anyhow::anyhow!("failed to load the most recent session"))?,
                    None => bail!("no saved sessions to resume"),
                }
            };
            if cli.worktree.is_some() {
                session.cwd = cwd.clone();
                session.native_session_id = None;
                session.worktree_branch = None;
            }
            let registry = Arc::new(discover_agents(&config).await);
            let app = App::new(
                config,
                registry,
                store,
                cwd,
                cli.agent,
                cli.model,
                Some(session),
            );
            tui::run_tui(app).await
        }
        Some(Commands::Worktree { action }) => match action {
            WorktreeAction::List => {
                for wt in list_worktrees(&cwd).await? {
                    let head = wt
                        .head
                        .as_deref()
                        .map(|h| h.chars().take(8).collect::<String>())
                        .unwrap_or_else(|| "-".into());
                    println!(
                        "{}  [{}] ({head})",
                        wt.path.display(),
                        wt.branch.as_deref().unwrap_or("detached")
                    );
                }
                Ok(())
            }
            WorktreeAction::Create { name } => {
                let wt = create_worktree(&cwd, &name).await?;
                println!(
                    "Created worktree: {} ({})",
                    wt.path.display(),
                    wt.branch.as_deref().unwrap_or("detached")
                );
                Ok(())
            }
            WorktreeAction::Remove { name } => {
                remove_worktree(&cwd, &name).await?;
                println!("Removed worktree: {name}");
                Ok(())
            }
        },
        None => {
            let store = Store::open(&Config::db_path())?;
            let registry = Arc::new(discover_agents(&config).await);
            let app = App::new(config, registry, store, cwd, cli.agent, cli.model, None);
            tui::run_tui(app).await
        }
    }
}
