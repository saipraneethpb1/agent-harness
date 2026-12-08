use serde_json::Value;

use crate::adapters::{
    AgentAdapter, AgentInfo, RunningTurn, TurnRequest, spawn_ndjson_command, summarize_json_input,
};
use crate::core::event::{AgentEvent, PermissionMode};

pub struct PiAdapter {
    info: AgentInfo,
}

impl PiAdapter {
    pub fn new(info: AgentInfo) -> Self {
        Self { info }
    }
}

impl AgentAdapter for PiAdapter {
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
        let mut args = vec!["-p".to_string(), "--mode".to_string(), "json".to_string()];

        if let Some(sid) = &req.native_session_id {
            args.push("--session".to_string());
            args.push(sid.clone());
        }

        if let Some(model) = &req.model {
            args.push("--model".to_string());
            args.push(model.clone());
        }

        if matches!(req.mode, PermissionMode::Auto | PermissionMode::AcceptEdits) {
            args.push("--approve".to_string());
        } else if req.mode == PermissionMode::Plan {
            args.push("--no-tools".to_string());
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
            parse_pi_line,
        )
    }
}

pub fn parse_pi_line(line: &str) -> Vec<AgentEvent> {
    let Ok(val) = serde_json::from_str::<Value>(line) else {
        return vec![AgentEvent::TextDelta(format!("{line}\n"))];
    };

    let mut events = Vec::new();
    let ev_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");

    match ev_type {
        "session" => {
            if let Some(id) = val.get("id").and_then(|v| v.as_str()) {
                events.push(AgentEvent::SessionInit {
                    native_session_id: id.to_string(),
                    model: None,
                });
            }
        }
        "message_update" => {
            if let Some(ev) = val.get("assistantMessageEvent") {
                let kind = ev.get("type").and_then(|v| v.as_str()).unwrap_or("");
                if kind == "text_delta"
                    && let Some(delta) = ev.get("delta").and_then(|v| v.as_str())
                {
                    events.push(AgentEvent::TextDelta(delta.to_string()));
                } else if kind == "thinking_delta"
                    && let Some(delta) = ev.get("delta").and_then(|v| v.as_str())
                {
                    events.push(AgentEvent::ThinkingDelta(delta.to_string()));
                }
            }
        }
        "tool_execution_start" => {
            let id = val
                .get("toolCallId")
                .and_then(|v| v.as_str())
                .unwrap_or("pi_tool")
                .to_string();
            let name = val
                .get("toolName")
                .and_then(|v| v.as_str())
                .unwrap_or("tool")
                .to_string();
            let summary = val
                .get("args")
                .map(summarize_json_input)
                .unwrap_or_default();
            events.push(AgentEvent::ToolStart {
                id,
                name,
                input_summary: summary,
            });
        }
        "tool_execution_end" => {
            let id = val
                .get("toolCallId")
                .and_then(|v| v.as_str())
                .unwrap_or("pi_tool")
                .to_string();
            let is_error = val
                .get("isError")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let output = val
                .get("result")
                .map(|r| {
                    r.get("content")
                        .and_then(|c| c.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|i| i.get("text").and_then(|t| t.as_str()))
                                .collect::<Vec<_>>()
                                .join("\n")
                        })
                        .unwrap_or_else(|| r.to_string())
                })
                .unwrap_or_default();
            events.push(AgentEvent::ToolEnd {
                id,
                output,
                is_error,
            });
        }
        "agent_end" => {
            events.push(AgentEvent::TurnComplete {
                final_text: None,
                usage: None,
            });
        }
        _ => {}
    }

    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pi_json_events() {
        let evs = parse_pi_line(r#"{"type":"session","id":"pi_sess_9"}"#);
        assert!(matches!(
            &evs[0],
            AgentEvent::SessionInit { native_session_id, .. } if native_session_id == "pi_sess_9"
        ));

        let evs = parse_pi_line(
            r#"{"type":"message_update","assistantMessageEvent":{"type":"text_delta","delta":"Hello Pi"}}"#,
        );
        assert!(matches!(&evs[0], AgentEvent::TextDelta(t) if t == "Hello Pi"));

        let evs = parse_pi_line(
            r#"{"type":"tool_execution_start","toolCallId":"p1","toolName":"bash","args":{"command":"ls"}}"#,
        );
        assert!(matches!(
            &evs[0],
            AgentEvent::ToolStart { id, name, input_summary }
            if id == "p1" && name == "bash" && input_summary == "ls"
        ));
    }
}
