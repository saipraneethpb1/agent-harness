use serde_json::{Value, json};
use std::collections::HashMap;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot};

use crate::adapters::{AgentAdapter, AgentInfo, RunningTurn, TurnRequest, summarize_json_input};
use crate::core::event::AgentEvent;

pub struct AcpAdapter {
    info: AgentInfo,
    args: Vec<String>,
    env: HashMap<String, String>,
}

impl AcpAdapter {
    pub fn new(info: AgentInfo, args: Vec<String>, env: HashMap<String, String>) -> Self {
        Self { info, args, env }
    }
}

impl AgentAdapter for AcpAdapter {
    fn id(&self) -> &str {
        &self.info.id
    }

    fn name(&self) -> &str {
        &self.info.name
    }

    fn info(&self) -> &AgentInfo {
        &self.info
    }

    fn spawn_turn(&self, req: TurnRequest) -> RunningTurn {
        let (tx, rx) = mpsc::channel::<AgentEvent>(256);
        let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();

        let binary = self.info.binary_path.clone();
        let mut args = self.args.clone();
        args.extend(req.extra_args);
        let mut env = self.env.clone();
        env.extend(req.env);
        let cwd = req.cwd;
        let prompt = req.prompt;

        tokio::spawn(async move {
            let mut cmd = Command::new(&binary);
            cmd.args(&args)
                .current_dir(&cwd)
                .envs(&env)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true);

            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    let _ = tx
                        .send(AgentEvent::Error(format!(
                            "Failed to start ACP agent {}: {e}",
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

            let mut stdin = child.stdin.take().expect("stdin piped");
            let stdout = child.stdout.take().expect("stdout piped");
            let mut reader = BufReader::new(stdout);

            let init_req = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": 1,
                    "clientCapabilities": {}
                }
            });
            if write_jsonrpc(&mut stdin, &init_req).await.is_err() {
                let _ = tx
                    .send(AgentEvent::Error("ACP initialize write failed".into()))
                    .await;
                let _ = tx
                    .send(AgentEvent::TurnComplete {
                        final_text: None,
                        usage: None,
                    })
                    .await;
                return;
            }

            let new_sess_req = json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "session/new",
                "params": {
                    "cwd": cwd.to_string_lossy(),
                    "mcpServers": []
                }
            });

            let mut line = String::new();
            let mut session_id: Option<String> = None;
            let mut prompt_sent = false;

            loop {
                line.clear();
                tokio::select! {
                    _ = &mut cancel_rx => {
                        let _ = child.kill().await;
                        let _ = tx.send(AgentEvent::Error("Cancelled by user".into())).await;
                        break;
                    }
                    read = reader.read_line(&mut line) => {
                        match read {
                            Ok(0) => break,
                            Ok(_) => {
                                let trimmed = line.trim();
                                if trimmed.is_empty() {
                                    continue;
                                }
                                let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
                                    continue;
                                };

                                if msg.get("id").and_then(|v| v.as_i64()) == Some(1) {
                                    let _ = write_jsonrpc(&mut stdin, &new_sess_req).await;
                                    continue;
                                }

                                if msg.get("id").and_then(|v| v.as_i64()) == Some(2) && !prompt_sent {
                                    if let Some(sid) = msg.get("result").and_then(|r| r.get("sessionId")).and_then(|v| v.as_str()) {
                                        session_id = Some(sid.to_string());
                                        let _ = tx.send(AgentEvent::SessionInit {
                                            native_session_id: sid.to_string(),
                                            model: None,
                                        }).await;
                                        let prompt_req = json!({
                                            "jsonrpc": "2.0",
                                            "id": 3,
                                            "method": "session/prompt",
                                            "params": {
                                                "sessionId": sid,
                                                "prompt": [{"type": "text", "text": prompt}]
                                            }
                                        });
                                        let _ = write_jsonrpc(&mut stdin, &prompt_req).await;
                                        prompt_sent = true;
                                    }
                                    continue;
                                }

                                if msg.get("id").and_then(|v| v.as_i64()) == Some(3) {
                                    if let Some(err) = msg.get("error") {
                                        let _ = tx.send(AgentEvent::Error(err.to_string())).await;
                                    }
                                    break;
                                }

                                if session_id.is_some() {
                                    for ev in parse_acp_notification(&msg) {
                                        let _ = tx.send(ev).await;
                                    }
                                }
                            }
                            Err(e) => {
                                let _ = tx.send(AgentEvent::Error(format!("ACP read error: {e}"))).await;
                                break;
                            }
                        }
                    }
                }
            }

            let _ = child.kill().await;
            let _ = tx
                .send(AgentEvent::TurnComplete {
                    final_text: None,
                    usage: None,
                })
                .await;
        });

        RunningTurn::new(rx, cancel_tx)
    }
}

async fn write_jsonrpc(stdin: &mut tokio::process::ChildStdin, val: &Value) -> std::io::Result<()> {
    let mut s = val.to_string();
    s.push('\n');
    stdin.write_all(s.as_bytes()).await?;
    stdin.flush().await
}

pub fn parse_acp_notification(msg: &Value) -> Vec<AgentEvent> {
    if msg.get("method").and_then(|v| v.as_str()) != Some("session/update") {
        return Vec::new();
    }
    let Some(update) = msg.get("params").and_then(|p| p.get("update")) else {
        return Vec::new();
    };
    let kind = update
        .get("sessionUpdate")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    match kind {
        "agent_message_chunk" => update
            .get("content")
            .and_then(|c| c.get("text"))
            .and_then(|v| v.as_str())
            .map(|t| vec![AgentEvent::TextDelta(t.to_string())])
            .unwrap_or_default(),
        "agent_thought_chunk" => update
            .get("content")
            .and_then(|c| c.get("text"))
            .and_then(|v| v.as_str())
            .map(|t| vec![AgentEvent::ThinkingDelta(t.to_string())])
            .unwrap_or_default(),
        "tool_call" => {
            let id = update
                .get("toolCallId")
                .and_then(|v| v.as_str())
                .unwrap_or("acp_tool")
                .to_string();
            let name = update
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("tool")
                .to_string();
            let summary = update
                .get("rawInput")
                .map(summarize_json_input)
                .unwrap_or_default();
            vec![AgentEvent::ToolStart {
                id,
                name,
                input_summary: summary,
            }]
        }
        "tool_call_update" => {
            let id = update
                .get("toolCallId")
                .and_then(|v| v.as_str())
                .unwrap_or("acp_tool")
                .to_string();
            let status = update.get("status").and_then(|v| v.as_str()).unwrap_or("");
            if status == "completed" || status == "failed" {
                let output = update
                    .get("rawOutput")
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                vec![AgentEvent::ToolEnd {
                    id,
                    output,
                    is_error: status == "failed",
                }]
            } else if let Some(chunk) = update.get("rawOutput").and_then(|v| v.as_str()) {
                vec![AgentEvent::ToolUpdate {
                    id,
                    output_chunk: chunk.to_string(),
                }]
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_acp_session_updates() {
        let msg = json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": { "type": "text", "text": "ACP works" }
                }
            }
        });
        let evs = parse_acp_notification(&msg);
        assert!(matches!(&evs[0], AgentEvent::TextDelta(t) if t == "ACP works"));
    }
}
