use serde_json::Value;

use crate::adapters::{
    AgentAdapter, AgentInfo, RunningTurn, TurnRequest, spawn_ndjson_command, summarize_json_input,
};
use crate::core::event::{AgentEvent, PermissionMode, TokenUsage};

pub struct ClaudeAdapter {
    info: AgentInfo,
}

impl ClaudeAdapter {
    pub fn new(info: AgentInfo) -> Self {
        Self { info }
    }
}

impl AgentAdapter for ClaudeAdapter {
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
            "--verbose".to_string(),
            "--include-partial-messages".to_string(),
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
        args.push("--".to_string());
        args.push(req.prompt);

        let mut saw_stream_deltas = false;
        spawn_ndjson_command(
            self.info.binary_path.clone(),
            args,
            req.cwd,
            req.env,
            None,
            move |line| parse_claude_line(line, &mut saw_stream_deltas),
        )
    }
}

pub fn parse_claude_line(line: &str, saw_stream_deltas: &mut bool) -> Vec<AgentEvent> {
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
        "stream_event" => {
            if let Some(inner) = val.get("event") {
                let inner_type = inner.get("type").and_then(|v| v.as_str()).unwrap_or("");
                if inner_type == "content_block_delta"
                    && let Some(delta) = inner.get("delta")
                {
                    let delta_type = delta.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    if delta_type == "text_delta"
                        && let Some(text) = delta.get("text").and_then(|v| v.as_str())
                    {
                        *saw_stream_deltas = true;
                        events.push(AgentEvent::TextDelta(text.to_string()));
                    } else if delta_type == "thinking_delta"
                        && let Some(thinking) = delta.get("thinking").and_then(|v| v.as_str())
                    {
                        events.push(AgentEvent::ThinkingDelta(thinking.to_string()));
                    }
                } else if inner_type == "content_block_start"
                    && let Some(cb) = inner.get("content_block")
                    && cb.get("type").and_then(|v| v.as_str()) == Some("tool_use")
                {
                    let id = cb
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("tool")
                        .to_string();
                    let name = cb
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("tool")
                        .to_string();
                    events.push(AgentEvent::ToolStart {
                        id,
                        name,
                        input_summary: String::new(),
                    });
                }
            }
        }
        "assistant" => {
            if let Some(content) = val
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(|c| c.as_array())
            {
                for block in content {
                    match block.get("type").and_then(|v| v.as_str()).unwrap_or("") {
                        "text" => {
                            if !*saw_stream_deltas
                                && let Some(t) = block.get("text").and_then(|v| v.as_str())
                            {
                                events.push(AgentEvent::TextDelta(t.to_string()));
                            }
                        }
                        "thinking" => {
                            if !*saw_stream_deltas
                                && let Some(t) = block.get("thinking").and_then(|v| v.as_str())
                            {
                                events.push(AgentEvent::ThinkingDelta(t.to_string()));
                            }
                        }
                        "tool_use" => {
                            let id = block
                                .get("id")
                                .and_then(|v| v.as_str())
                                .unwrap_or("tool")
                                .to_string();
                            let name = block
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("tool")
                                .to_string();
                            let summary = block
                                .get("input")
                                .map(summarize_json_input)
                                .unwrap_or_default();
                            events.push(AgentEvent::ToolStart {
                                id,
                                name,
                                input_summary: summary,
                            });
                        }
                        _ => {}
                    }
                }
            }
        }
        "user" => {
            if let Some(content) = val
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(|c| c.as_array())
            {
                for block in content {
                    if block.get("type").and_then(|v| v.as_str()) == Some("tool_result") {
                        let id = block
                            .get("tool_use_id")
                            .and_then(|v| v.as_str())
                            .unwrap_or("tool")
                            .to_string();
                        let is_error = block
                            .get("is_error")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        let output = extract_tool_result_text(block.get("content"));
                        events.push(AgentEvent::ToolEnd {
                            id,
                            output,
                            is_error,
                        });
                    }
                }
            }
        }
        "result" => {
            if let Some(sid) = val.get("session_id").and_then(|v| v.as_str()) {
                events.push(AgentEvent::SessionInit {
                    native_session_id: sid.to_string(),
                    model: None,
                });
            }
            let usage = extract_usage(&val);
            let final_text = val
                .get("result")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            if val
                .get("is_error")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                let msg = final_text
                    .clone()
                    .unwrap_or_else(|| "Claude returned an error".to_string());
                events.push(AgentEvent::Error(msg));
            }
            events.push(AgentEvent::TurnComplete { final_text, usage });
        }
        _ => {}
    }

    events
}

fn extract_tool_result_text(content: Option<&Value>) -> String {
    let Some(c) = content else {
        return String::new();
    };
    if let Some(s) = c.as_str() {
        return s.to_string();
    }
    if let Some(arr) = c.as_array() {
        let mut out = Vec::new();
        for item in arr {
            if let Some(t) = item.get("text").and_then(|v| v.as_str()) {
                out.push(t);
            }
        }
        return out.join("\n");
    }
    c.to_string()
}

fn extract_usage(val: &Value) -> Option<TokenUsage> {
    let u = val.get("usage");
    let cost = val.get("total_cost_usd").and_then(|v| v.as_f64());
    if u.is_none() && cost.is_none() {
        return None;
    }
    Some(TokenUsage {
        input_tokens: u
            .and_then(|v| v.get("input_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        output_tokens: u
            .and_then(|v| v.get("output_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        cache_read_tokens: u
            .and_then(|v| v.get("cache_read_input_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        cost_usd: cost,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_claude_stream_events() {
        let mut saw = false;
        let init = parse_claude_line(
            r#"{"type":"system","subtype":"init","session_id":"abc-123","model":"claude-opus-4"}"#,
            &mut saw,
        );
        assert!(matches!(
            &init[0],
            AgentEvent::SessionInit { native_session_id, model }
            if native_session_id == "abc-123" && model.as_deref() == Some("claude-opus-4")
        ));

        let delta = parse_claude_line(
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Hello"}}}"#,
            &mut saw,
        );
        assert!(saw);
        assert!(matches!(&delta[0], AgentEvent::TextDelta(t) if t == "Hello"));

        let tool = parse_claude_line(
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"cargo test"}}]}}"#,
            &mut saw,
        );
        assert!(matches!(
            &tool[0],
            AgentEvent::ToolStart { id, name, input_summary }
            if id == "t1" && name == "Bash" && input_summary == "cargo test"
        ));

        let res = parse_claude_line(
            r#"{"type":"result","result":"Hello","total_cost_usd":0.02,"usage":{"input_tokens":50,"output_tokens":25}}"#,
            &mut saw,
        );
        assert!(matches!(
            &res[0],
            AgentEvent::TurnComplete {
                usage: Some(u),
                ..
            } if u.total_tokens() == 75 && u.cost_usd == Some(0.02)
        ));
    }
}
