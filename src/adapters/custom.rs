use crate::adapters::{AgentAdapter, AgentInfo, RunningTurn, TurnRequest, spawn_ndjson_command};
use crate::config::CustomAgentConfig;
use crate::core::event::AgentEvent;

pub struct CustomAdapter {
    info: AgentInfo,
    cfg: CustomAgentConfig,
}

impl CustomAdapter {
    pub fn new(info: AgentInfo, cfg: CustomAgentConfig) -> Self {
        Self { info, cfg }
    }
}

impl AgentAdapter for CustomAdapter {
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
        let mut args = self.cfg.args.clone();
        args.extend(req.extra_args);

        let stdin_payload = if self.cfg.pass_prompt_via_stdin {
            Some(req.prompt)
        } else {
            if let Some(flag) = &self.cfg.prompt_arg {
                args.push(flag.clone());
            }
            args.push(req.prompt);
            None
        };

        let mut env = self.cfg.env.clone();
        env.extend(req.env);

        spawn_ndjson_command(
            self.info.binary_path.clone(),
            args,
            req.cwd,
            env,
            stdin_payload,
            |line| vec![AgentEvent::TextDelta(format!("{line}\n"))],
        )
    }
}
