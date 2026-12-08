use serde_json::Value;

use crate::adapters::claude::parse_claude_line;
use crate::adapters::{
    AgentAdapter, AgentInfo, RunningTurn, TurnRequest, spawn_ndjson_command, summarize_json_input,
};
use crate::core::event::{AgentEvent, PermissionMode};

pub struct GrokAdapter {
    info: AgentInfo,
}

impl GrokAdapter {
    pub fn new(info: AgentInfo) -> Self {
        Self { info }
    }
}

impl AgentAdapter for GrokAdapter {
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
            "--output-format".to_string(),
            "streaming-json".to_string(),
            "--include-partial-messages".to_string(),
            "--cwd".to_string(),
            req.cwd.to_string_lossy().to_string(),
        ];

        if let Some(sid) = &req.native_session_id {
            args.push("-r".to_string());
            args.push(sid.clone());
        }

        if let Some(model) = &req.model {
            args.push("-m".to_string());
            args.push(model.clone());
        }

        match req.mode {
            PermissionMode::Auto => {
                args.push("--permission-mode".to_string());
                args.push("auto".to_string());
            }
            PermissionMode::AcceptEdits => {
                args.push("--permission-mode".to_string());
                args.push("acceptEdits".to_string());
            }
            PermissionMode::Plan => {
                args.push("--permission-mode".to_string());
                args.push("plan".to_string());
            }
            PermissionMode::Default => {}
        }

        args.extend(req.extra_args);
        args.push("-p".to_string());
        args.push("--".to_string());
        args.push(req.prompt);

        let mut saw_deltas = false;
        spawn_ndjson_command(
            self.info.binary_path.clone(),
            args,
            req.cwd,
            req.env,
            None,
            move |line| parse_grok_line(line, &mut saw_deltas),
        )
    }
}

pub fn parse_grok_line(line: &str, saw_deltas: &mut bool) -> Vec<AgentEvent> {
    let Ok(val) = serde_json::from_str::<Value>(line) else {
        return vec![AgentEvent::TextDelta(format!("{line}\n"))];
    };

    let ev_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
    match ev_type {
        "text_delta" | "delta" => {
            if let Some(t) = val
                .get("text")
                .or_else(|| val.get("delta"))
                .and_then(|v| v.as_str())
            {
                *saw_deltas = true;
                return vec![AgentEvent::TextDelta(t.to_string())];
            }
            Vec::new()
        }
        "thinking_delta" => {
            if let Some(t) = val
                .get("thinking")
                .or_else(|| val.get("text"))
                .and_then(|v| v.as_str())
            {
                return vec![AgentEvent::ThinkingDelta(t.to_string())];
            }
            Vec::new()
        }
        "tool_start" | "tool_use" => {
            let id = val
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("grok_tool")
                .to_string();
            let name = val
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("tool")
                .to_string();
            let input_summary = val
                .get("input")
                .map(summarize_json_input)
                .unwrap_or_default();
            vec![AgentEvent::ToolStart {
                id,
                name,
                input_summary,
            }]
        }
        "tool_end" | "tool_result" => {
            let id = val
                .get("id")
                .or_else(|| val.get("tool_use_id"))
                .and_then(|v| v.as_str())
                .unwrap_or("grok_tool")
                .to_string();
            let output = val
                .get("output")
                .or_else(|| val.get("content"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let is_error = val
                .get("is_error")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            vec![AgentEvent::ToolEnd {
                id,
                output,
                is_error,
            }]
        }
        _ => parse_claude_line(line, saw_deltas),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_grok_streaming_json() {
        let mut saw = false;
        let evs = parse_grok_line(r#"{"type":"text_delta","text":"Hi from Grok"}"#, &mut saw);
        assert!(saw);
        assert!(matches!(&evs[0], AgentEvent::TextDelta(t) if t == "Hi from Grok"));

        let evs = parse_grok_line(
            r#"{"type":"tool_start","id":"g1","name":"shell","input":{"command":"cargo check"}}"#,
            &mut saw,
        );
        assert!(matches!(
            &evs[0],
            AgentEvent::ToolStart { id, name, input_summary }
            if id == "g1" && name == "shell" && input_summary == "cargo check"
        ));
    }
}
