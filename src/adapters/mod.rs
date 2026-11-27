pub mod acp;
pub mod agy;
pub mod claude;
pub mod codex;
pub mod cursor;
pub mod custom;
pub mod discovery;
pub mod grok;
pub mod models;
pub mod opencode;
pub mod pi;

use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot};

use crate::core::event::{AgentEvent, PermissionMode};

#[derive(Debug, Clone)]
pub struct AgentInfo {
    pub id: String,
    pub name: String,
    pub binary_path: PathBuf,
    pub version: Option<String>,
    pub provider_hint: String,
    pub available: bool,
}

#[derive(Debug, Clone)]
pub struct TurnRequest {
    pub prompt: String,
    pub cwd: PathBuf,
    pub model: Option<String>,
    pub mode: PermissionMode,
    pub native_session_id: Option<String>,
    pub extra_args: Vec<String>,
    pub env: HashMap<String, String>,
}

pub struct RunningTurn {
    pub rx: mpsc::Receiver<AgentEvent>,
    cancel_tx: Option<oneshot::Sender<()>>,
}

impl RunningTurn {
    pub fn new(rx: mpsc::Receiver<AgentEvent>, cancel_tx: oneshot::Sender<()>) -> Self {
        Self {
            rx,
            cancel_tx: Some(cancel_tx),
        }
    }

    pub fn cancel(&mut self) {
        if let Some(tx) = self.cancel_tx.take() {
            let _ = tx.send(());
        }
    }
}

pub trait AgentAdapter: Send + Sync {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    fn info(&self) -> &AgentInfo;
    fn spawn_turn(&self, req: TurnRequest) -> RunningTurn;
}

pub struct AdapterRegistry {
    adapters: Vec<Arc<dyn AgentAdapter>>,
}

impl AdapterRegistry {
    pub fn new(adapters: Vec<Arc<dyn AgentAdapter>>) -> Self {
        Self { adapters }
    }

    pub fn all(&self) -> &[Arc<dyn AgentAdapter>] {
        &self.adapters
    }

    pub fn available(&self) -> Vec<Arc<dyn AgentAdapter>> {
        self.adapters
            .iter()
            .filter(|a| a.info().available)
            .cloned()
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn AgentAdapter>> {
        self.adapters
            .iter()
            .find(|a| a.id().eq_ignore_ascii_case(id))
            .cloned()
    }

    pub fn default_adapter(
        &self,
        preferred: Option<&str>,
        priority: &[String],
    ) -> Option<Arc<dyn AgentAdapter>> {
        if let Some(pref) = preferred
            && let Some(found) = self.get(pref)
            && found.info().available
        {
            return Some(found);
        }
        for id in priority {
            if let Some(found) = self.get(id)
                && found.info().available
            {
                return Some(found);
            }
        }
        self.available().into_iter().next()
    }
}

pub(crate) fn spawn_ndjson_command<F>(
    binary: PathBuf,
    args: Vec<String>,
    cwd: PathBuf,
    env: HashMap<String, String>,
    stdin_payload: Option<String>,
    mut parse_line: F,
) -> RunningTurn
where
    F: FnMut(&str) -> Vec<AgentEvent> + Send + 'static,
{
    let (tx, rx) = mpsc::channel::<AgentEvent>(256);
    let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();

    tokio::spawn(async move {
        let mut cmd = Command::new(&binary);
        cmd.args(&args)
            .current_dir(&cwd)
            .envs(&env)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        if stdin_payload.is_some() {
            cmd.stdin(Stdio::piped());
        } else {
            cmd.stdin(Stdio::null());
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = tx
                    .send(AgentEvent::Error(format!(
                        "Failed to start {}: {e}",
                        binary.display()
                    )))
                    .await;
                let _ = tx
                    .send(AgentEvent::TurnComplete {
                        final_text: None,
                        usage: None,
                    })
                    .await;
                return;
            }
        };

        if let Some(payload) = stdin_payload
            && let Some(mut stdin) = child.stdin.take()
        {
            let _ = stdin.write_all(payload.as_bytes()).await;
            let _ = stdin.shutdown().await;
        }

        let stdout = child.stdout.take().expect("stdout piped");
        let stderr = child.stderr.take().expect("stderr piped");

        let stderr_task = tokio::spawn(async move {
            let mut reader = BufReader::new(stderr);
            let mut buf = String::new();
            let mut lines = Vec::new();
            while let Ok(n) = reader.read_line(&mut buf).await {
                if n == 0 {
                    break;
                }
                let trimmed = buf.trim().to_string();
                if !trimmed.is_empty() {
                    lines.push(trimmed);
                }
                buf.clear();
            }
            lines.join("\n")
        });

        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        let mut saw_complete = false;
        let mut cancelled = false;

        loop {
            line.clear();
            tokio::select! {
                _ = &mut cancel_rx => {
                    cancelled = true;
                    let _ = child.kill().await;
                    let _ = tx.send(AgentEvent::Error("Cancelled by user".into())).await;
                    break;
                }
                read_res = reader.read_line(&mut line) => {
                    match read_res {
                        Ok(0) => break,
                        Ok(_) => {
                            let trimmed = line.trim();
                            if trimmed.is_empty() {
                                continue;
                            }
                            for ev in parse_line(trimmed) {
                                if matches!(ev, AgentEvent::TurnComplete { .. }) {
                                    saw_complete = true;
                                }
                                if tx.send(ev).await.is_err() {
                                    let _ = child.kill().await;
                                    return;
                                }
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(AgentEvent::Error(format!("Stream read error: {e}"))).await;
                            break;
                        }
                    }
                }
            }
        }

        let status = child.wait().await.ok();
        let stderr_out = stderr_task.await.unwrap_or_default();

        if !cancelled
            && let Some(st) = status
            && !st.success()
        {
            let detail = if stderr_out.is_empty() {
                format!("Process exited with status {st}")
            } else {
                let tail: String = stderr_out.chars().take(600).collect();
                format!("Process exited with {st}: {tail}")
            };
            let _ = tx.send(AgentEvent::Error(detail)).await;
        }

        if !saw_complete {
            let _ = tx
                .send(AgentEvent::TurnComplete {
                    final_text: None,
                    usage: None,
                })
                .await;
        }
    });

    RunningTurn::new(rx, cancel_tx)
}

pub(crate) fn summarize_json_input(val: &Value) -> String {
    if let Some(s) = val.as_str() {
        return truncate_str(s, 120);
    }
    if let Some(obj) = val.as_object() {
        for key in [
            "command",
            "cmd",
            "file_path",
            "path",
            "pattern",
            "query",
            "url",
            "description",
        ] {
            if let Some(v) = obj.get(key).and_then(|v| v.as_str()) {
                return truncate_str(v, 120);
            }
        }
        return truncate_str(&val.to_string(), 120);
    }
    truncate_str(&val.to_string(), 120)
}

pub(crate) fn truncate_str(s: &str, max_chars: usize) -> String {
    let single_line = s.replace('\n', " ");
    let count = single_line.chars().count();
    if count <= max_chars {
        single_line
    } else {
        let head: String = single_line.chars().take(max_chars).collect();
        format!("{head}...")
    }
}
