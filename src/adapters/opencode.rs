use serde_json::Value;

use crate::adapters::{
    AgentAdapter, AgentInfo, RunningTurn, TurnRequest, spawn_ndjson_command, summarize_json_input,
};
use crate::core::event::{AgentEvent, PermissionMode, TokenUsage};

pub struct OpenCodeAdapter {
    info: AgentInfo,
}

impl OpenCodeAdapter {
    pub fn new(info: AgentInfo) -> Self {
        Self { info }
    }
}

impl AgentAdapter for OpenCodeAdapter {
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
            "run".to_string(),
            "--format".to_string(),
            "json".to_string(),
            "--thinking".to_string(),
        ];

        if let Some(sid) = &req.native_session_id {
            args.push("-s".to_string());
            args.push(sid.clone());
        }

        if let Some(model) = &req.model {
            args.push("-m".to_string());
            args.push(model.clone());
        }

        if matches!(req.mode, PermissionMode::Auto | PermissionMode::AcceptEdits) {
            args.push("--auto".to_string());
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
            parse_opencode_line,
        )
    }
}

pub fn parse_opencode_line(line: &str) -> Vec<AgentEvent> {
    let Ok(val) = serde_json::from_str::<Value>(line) else {
        return vec![AgentEvent::TextDelta(format!("{line}\n"))];
    };

    let mut events = Vec::new();
    if let Some(sid) = val
        .get("sessionID")
        .or_else(|| val.get("session_id"))
        .and_then(|v| v.as_str())
    {
        events.push(AgentEvent::SessionInit {
            native_session_id: sid.to_string(),
            model: None,
        });
    }

    let ev_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let part = val.get("part").unwrap_or(&val);

    match ev_type {
        "text" => {
            if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                events.push(AgentEvent::TextDelta(t.to_string()));
            }
        }
        "reasoning" | "thinking" => {
            if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                events.push(AgentEvent::ThinkingDelta(t.to_string()));
            }
        }
        "tool_use" => {
            let id = part
                .get("callID")
                .or_else(|| part.get("id"))
                .and_then(|v| v.as_str())
                .unwrap_or("oc_tool")
                .to_string();
            let name = part
                .get("tool")
                .or_else(|| part.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("tool")
                .to_string();
            let state = part.get("state").unwrap_or(part);
            let status = state.get("status").and_then(|v| v.as_str()).unwrap_or("");
            let input_summary = state
                .get("input")
                .map(summarize_json_input)
                .unwrap_or_default();

            events.push(AgentEvent::ToolStart {
                id: id.clone(),
                name,
                input_summary,
            });
            if status == "completed" || status == "error" {
                let out = state
                    .get("output")
                    .or_else(|| state.get("error"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                events.push(AgentEvent::ToolEnd {
                    id,
                    output: out,
                    is_error: status == "error",
                });
            }
        }
        "step_finish" => {
            let tokens = part.get("tokens");
            let cost = part.get("cost").and_then(|v| v.as_f64());
            let usage = if tokens.is_some() || cost.is_some() {
                Some(TokenUsage {
                    input_tokens: tokens
                        .and_then(|t| t.get("input"))
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0),
                    output_tokens: tokens
                        .and_then(|t| t.get("output"))
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0),
                    cache_read_tokens: tokens
                        .and_then(|t| t.get("cache"))
                        .and_then(|c| c.get("read"))
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0),
                    cost_usd: cost,
                })
            } else {
                None
            };
            if let Some(u) = usage {
                events.push(AgentEvent::Usage(u));
            }
        }
        "error" => {
            let msg = val
                .get("error")
                .or_else(|| val.get("message"))
                .and_then(|v| v.as_str())
                .unwrap_or("OpenCode error")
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
    fn parses_opencode_json() {
        let evs = parse_opencode_line(
            r#"{"type":"text","sessionID":"oc_1","part":{"text":"Refactored module."}}"#,
        );
        assert!(evs.iter().any(|e| matches!(e, AgentEvent::SessionInit { native_session_id, .. } if native_session_id == "oc_1")));
        assert!(
            evs.iter()
                .any(|e| matches!(e, AgentEvent::TextDelta(t) if t == "Refactored module."))
        );
    }
}
