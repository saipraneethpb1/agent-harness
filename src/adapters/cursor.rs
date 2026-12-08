use serde_json::Value;

use crate::adapters::{
    AgentAdapter, AgentInfo, RunningTurn, TurnRequest, spawn_ndjson_command, summarize_json_input,
};
use crate::core::event::{AgentEvent, PermissionMode};

pub struct CursorAdapter {
    info: AgentInfo,
}

impl CursorAdapter {
    pub fn new(info: AgentInfo) -> Self {
        Self { info }
    }
}

impl AgentAdapter for CursorAdapter {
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
        let mut args = vec![
            "-p".to_string(),
            "--output-format".to_string(),
            "stream-json".to_string(),
            "--stream-partial-output".to_string(),
            "--trust".to_string(),
            "--workspace".to_string(),
            req.cwd.to_string_lossy().to_string(),
        ];

        if let Some(sid) = &req.native_session_id {
            args.push("--resume".to_string());
            args.push(sid.clone());
        }

        if let Some(model) = &req.model {
            args.push("--model".to_string());
            args.push(model.clone());
        }

        match req.mode {
            PermissionMode::Auto => args.push("--force".to_string()),
            PermissionMode::AcceptEdits => args.push("--auto-review".to_string()),
            PermissionMode::Plan => {
                args.push("--mode".to_string());
                args.push("plan".to_string());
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
            parse_cursor_line,
        )
    }
}

pub fn parse_cursor_line(line: &str) -> Vec<AgentEvent> {
    let Ok(val) = serde_json::from_str::<Value>(line) else {
        return vec![AgentEvent::TextDelta(format!("{line}\n"))];
    };

    let mut events = Vec::new();
    let ev_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");

    match ev_type {
        "system" => {
            if let Some(sid) = val.get("session_id").and_then(|v| v.as_str()) {
                let model = val
                    .get("model")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                events.push(AgentEvent::SessionInit {
                    native_session_id: sid.to_string(),
                    model,
                });
            }
        }
        "thinking" => {
            if let Some(t) = val.get("text").and_then(|v| v.as_str()) {
                events.push(AgentEvent::ThinkingDelta(t.to_string()));
            }
        }
        "assistant" => {
            if let Some(content) = val
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(|c| c.as_array())
            {
                for block in content {
                    if let Some(t) = block.get("text").and_then(|v| v.as_str()) {
                        events.push(AgentEvent::TextDelta(t.to_string()));
                    }
                }
            } else if let Some(t) = val.get("text").and_then(|v| v.as_str()) {
                events.push(AgentEvent::TextDelta(t.to_string()));
            }
        }
        "tool_call" => {
            let subtype = val.get("subtype").and_then(|v| v.as_str()).unwrap_or("");
            let id = val
                .get("call_id")
                .or_else(|| val.get("id"))
                .and_then(|v| v.as_str())
                .unwrap_or("cursor_tool")
                .to_string();
            let tool_obj = val.get("tool_call").unwrap_or(&val);
            let (name, summary) = extract_cursor_tool(tool_obj);
            if subtype == "completed" || subtype == "result" {
                let output = tool_obj
                    .get("result")
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                let is_error = tool_obj.get("error").is_some();
                events.push(AgentEvent::ToolEnd {
                    id,
                    output,
                    is_error,
                });
            } else {
                events.push(AgentEvent::ToolStart {
                    id,
                    name,
                    input_summary: summary,
                });
            }
        }
        "result" => {
            if let Some(sid) = val.get("session_id").and_then(|v| v.as_str()) {
                events.push(AgentEvent::SessionInit {
                    native_session_id: sid.to_string(),
                    model: None,
                });
            }
            let final_text = val
                .get("result")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            if val
                .get("is_error")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                events.push(AgentEvent::Error(
                    final_text
                        .clone()
                        .unwrap_or_else(|| "Cursor Agent error".into()),
                ));
            }
            events.push(AgentEvent::TurnComplete {
                final_text,
                usage: None,
            });
        }
        _ => {}
    }

    events
}

fn extract_cursor_tool(obj: &Value) -> (String, String) {
    if let Some(map) = obj.as_object() {
        for (k, v) in map {
            if k.ends_with("ToolCall") {
                let clean = k.trim_end_matches("ToolCall").to_string();
                let summary = v
                    .get("args")
                    .map(summarize_json_input)
                    .unwrap_or_else(|| summarize_json_input(v));
                return (clean, summary);
            }
        }
    }
    let name = obj
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("tool")
        .to_string();
    let summary = obj
        .get("args")
        .or_else(|| obj.get("input"))
        .map(summarize_json_input)
        .unwrap_or_default();
    (name, summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cursor_stream_json() {
        let evs = parse_cursor_line(
            r#"{"type":"system","session_id":"cur_1","model":"sonnet-4-thinking"}"#,
        );
        assert!(matches!(
            &evs[0],
            AgentEvent::SessionInit { native_session_id, .. } if native_session_id == "cur_1"
        ));

        let evs = parse_cursor_line(
            r#"{"type":"tool_call","subtype":"started","call_id":"c1","tool_call":{"shellToolCall":{"args":{"command":"ls -la"}}}}"#,
        );
        assert!(matches!(
            &evs[0],
            AgentEvent::ToolStart { id, name, input_summary }
            if id == "c1" && name == "shell" && input_summary == "ls -la"
        ));

        let evs = parse_cursor_line(r#"{"type":"result","result":"Finished","is_error":false}"#);
        assert!(matches!(
            &evs[0],
            AgentEvent::TurnComplete { final_text: Some(t), .. } if t == "Finished"
        ));
    }
}
