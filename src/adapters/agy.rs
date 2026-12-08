use crate::adapters::claude::parse_claude_line;
use crate::adapters::{AgentAdapter, AgentInfo, RunningTurn, TurnRequest, spawn_ndjson_command};
use crate::core::event::PermissionMode;

pub struct AgyAdapter {
    info: AgentInfo,
}

impl AgyAdapter {
    pub fn new(info: AgentInfo) -> Self {
        Self { info }
    }
}

impl AgentAdapter for AgyAdapter {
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
                args.push("--mode".to_string());
                args.push("auto".to_string());
            }
            PermissionMode::AcceptEdits => {
                args.push("--mode".to_string());
                args.push("accept-edits".to_string());
            }
            PermissionMode::Plan => {
                args.push("--mode".to_string());
                args.push("plan".to_string());
            }
            PermissionMode::Default => {}
        }

        args.extend(req.extra_args);
        args.push("--".to_string());
        args.push(req.prompt);

        let mut saw_deltas = false;
        spawn_ndjson_command(
            self.info.binary_path.clone(),
            args,
            req.cwd,
            req.env,
            None,
            move |line| parse_claude_line(line, &mut saw_deltas),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::event::AgentEvent;

    #[test]
    fn parses_agy_stream_json() {
        let mut saw = false;
        let evs = parse_claude_line(
            r#"{"type":"system","session_id":"agy_sess_1","model":"gemini-pro"}"#,
            &mut saw,
        );
        assert!(matches!(
            &evs[0],
            AgentEvent::SessionInit { native_session_id, .. } if native_session_id == "agy_sess_1"
        ));
    }
}
