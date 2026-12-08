use serde_json::Value;

use crate::adapters::{
    AgentAdapter, AgentInfo, RunningTurn, TurnRequest, spawn_ndjson_command, truncate_str,
};
use crate::core::event::{AgentEvent, PermissionMode, TokenUsage};

pub struct CodexAdapter {
    info: AgentInfo,
}

impl CodexAdapter {
    pub fn new(info: AgentInfo) -> Self {
        Self { info }
    }
}

impl AgentAdapter for CodexAdapter {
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
        let mut args = vec!["exec".to_string(), "--skip-git-repo-check".to_string()];

        if let Some(sid) = &req.native_session_id {
            args.push("resume".to_string());
            args.push(sid.clone());
        }

        args.push("--json".to_string());

        if let Some(model) = &req.model {
            args.push("-m".to_string());
            args.push(model.clone());
        }

        match req.mode {
            PermissionMode::Auto => {
                args.push("--dangerously-bypass-approvals-and-sandbox".to_string());
            }
            PermissionMode::Plan => {
                args.push("-s".to_string());
                args.push("read-only".to_string());
            }
            PermissionMode::AcceptEdits => {
                args.push("-s".to_string());
                args.push("workspace-write".to_string());
            }
            PermissionMode::Default => {}
        }

        args.extend(req.extra_args);
        args.push("--".to_string());
        args.push(req.prompt);

        spawn_ndjson_command(
            self.info.binary_path.clone(),
            args,
            req.cwd,
            req.env,
            None,
            parse_codex_line,
        )
    }
}

pub fn parse_codex_line(line: &str) -> Vec<AgentEvent> {
    let Ok(val) = serde_json::from_str::<Value>(line) else {
        return vec![AgentEvent::TextDelta(format!("{line}\n"))];
    };

    let mut events = Vec::new();
    let ev_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");

    match ev_type {
        "thread.started" => {
            if let Some(tid) = val.get("thread_id").and_then(|v| v.as_str()) {
                events.push(AgentEvent::SessionInit {
                    native_session_id: tid.to_string(),
                    model: None,
                });
            }
        }
        "item.started" => {
            if let Some(item) = val.get("item") {
                let item_type = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
                let id = item
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("item")
                    .to_string();
                match item_type {
                    "command_execution" => {
                        let cmd = item
                            .get("command")
                            .and_then(|v| v.as_str())
                            .unwrap_or("shell");
                        events.push(AgentEvent::ToolStart {
                            id,
                            name: "Shell".into(),
                            input_summary: truncate_str(cmd, 120),
                        });
                    }
                    "file_change" => {
                        events.push(AgentEvent::ToolStart {
                            id,
                            name: "Edit".into(),
                            input_summary: "modifying files".into(),
                        });
                    }
                    "mcp_tool_call" => {
                        let name = item
                            .get("tool")
                            .and_then(|v| v.as_str())
                            .unwrap_or("mcp")
                            .to_string();
                        events.push(AgentEvent::ToolStart {
                            id,
                            name,
                            input_summary: String::new(),
                        });
                    }
                    _ => {}
                }
            }
        }
        "item.completed" => {
            if let Some(item) = val.get("item") {
                let item_type = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
                let id = item
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("item")
                    .to_string();
                match item_type {
                    "agent_message" => {
                        if let Some(text) = item.get("text").and_then(|v| v.as_str()) {
                            events.push(AgentEvent::TextDelta(text.to_string()));
                        }
                    }
                    "reasoning" => {
                        if let Some(text) = item.get("text").and_then(|v| v.as_str()) {
                            events.push(AgentEvent::ThinkingDelta(text.to_string()));
                        }
                    }
                    "command_execution" => {
                        let out = item
                            .get("aggregated_output")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let exit_code = item.get("exit_code").and_then(|v| v.as_i64()).unwrap_or(0);
                        events.push(AgentEvent::ToolEnd {
                            id,
                            output: out,
                            is_error: exit_code != 0,
                        });
                    }
                    "file_change" => {
                        let summary = item
                            .get("changes")
                            .and_then(|c| c.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|e| e.get("path").and_then(|p| p.as_str()))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            })
                            .unwrap_or_default();
                        events.push(AgentEvent::ToolEnd {
                            id,
                            output: summary,
                            is_error: false,
                        });
                    }
                    "mcp_tool_call" => {
                        let is_err = item.get("error").is_some();
                        let out = item
                            .get("result")
                            .or_else(|| item.get("error"))
                            .map(|v| v.to_string())
                            .unwrap_or_default();
                        events.push(AgentEvent::ToolEnd {
                            id,
                            output: out,
                            is_error: is_err,
                        });
                    }
                    _ => {}
                }
            }
        }
        "turn.completed" => {
            let usage = val.get("usage").map(|u| TokenUsage {
                input_tokens: u.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
                output_tokens: u.get("output_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
                cache_read_tokens: u
                    .get("cached_input_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0),
                cost_usd: None,
            });
            events.push(AgentEvent::TurnComplete {
                final_text: None,
                usage,
            });
        }
        "turn.failed" | "error" => {
            let msg = val
                .get("message")
                .or_else(|| val.get("error").and_then(|e| e.get("message")))
                .and_then(|v| v.as_str())
                .unwrap_or("Codex error")
                .to_string();
            events.push(AgentEvent::Error(msg));
        }
        _ => {}
    }

    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_codex_exec_json() {
        let evs = parse_codex_line(r#"{"type":"thread.started","thread_id":"th_42"}"#);
        assert!(matches!(
            &evs[0],
            AgentEvent::SessionInit { native_session_id, .. } if native_session_id == "th_42"
        ));

        let evs = parse_codex_line(
            r#"{"type":"item.started","item":{"id":"cmd1","type":"command_execution","command":"git status"}}"#,
        );
        assert!(matches!(
            &evs[0],
            AgentEvent::ToolStart { id, name, input_summary }
            if id == "cmd1" && name == "Shell" && input_summary == "git status"
        ));

        let evs = parse_codex_line(
            r#"{"type":"item.completed","item":{"id":"msg1","type":"agent_message","text":"All checks pass."}}"#,
        );
        assert!(matches!(&evs[0], AgentEvent::TextDelta(t) if t == "All checks pass."));

        let evs = parse_codex_line(
            r#"{"type":"turn.completed","usage":{"input_tokens":200,"output_tokens":80,"cached_input_tokens":50}}"#,
        );
        assert!(matches!(
            &evs[0],
            AgentEvent::TurnComplete { usage: Some(u), .. } if u.total_tokens() == 280
        ));
    }
}
