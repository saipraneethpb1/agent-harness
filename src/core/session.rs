use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

use crate::adapters::models::format_model_display;
use crate::core::event::{AgentEvent, PermissionMode, TokenUsage};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    Running,
    Success,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallRecord {
    pub id: String,
    pub name: String,
    pub input_summary: String,
    pub output: String,
    pub status: ToolStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub role: Role,
    pub content: String,
    pub thinking: String,
    pub tool_calls: Vec<ToolCallRecord>,
    pub timestamp: DateTime<Utc>,
}

impl Message {
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            role: Role::User,
            content: content.into(),
            thinking: String::new(),
            tool_calls: Vec::new(),
            timestamp: Utc::now(),
        }
    }

    pub fn assistant() -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            role: Role::Assistant,
            content: String::new(),
            thinking: String::new(),
            tool_calls: Vec::new(),
            timestamp: Utc::now(),
        }
    }

    pub fn system(content: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            role: Role::System,
            content: content.into(),
            thinking: String::new(),
            tool_calls: Vec::new(),
            timestamp: Utc::now(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SessionStatus {
    #[default]
    Idle,
    Running,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub agent_id: String,
    pub model: Option<String>,
    pub mode: PermissionMode,
    pub cwd: PathBuf,
    pub worktree_branch: Option<String>,
    pub native_session_id: Option<String>,
    pub messages: Vec<Message>,
    pub usage: TokenUsage,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(skip)]
    pub status: SessionStatus,
    #[serde(skip)]
    pub last_error: Option<String>,
}

impl Session {
    pub fn new(
        agent_id: impl Into<String>,
        model: Option<String>,
        mode: PermissionMode,
        cwd: PathBuf,
    ) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4().to_string(),
            title: "New Session".to_string(),
            agent_id: agent_id.into(),
            model,
            mode,
            cwd,
            worktree_branch: None,
            native_session_id: None,
            messages: Vec::new(),
            usage: TokenUsage::default(),
            created_at: now,
            updated_at: now,
            status: SessionStatus::Idle,
            last_error: None,
        }
    }

    pub fn display_model(&self) -> Option<String> {
        self.model
            .as_deref()
            .filter(|m| !m.trim().is_empty())
            .map(format_model_display)
    }

    pub fn active_running_tool(&self) -> Option<&ToolCallRecord> {
        self.messages
            .iter()
            .rev()
            .find(|m| m.role == Role::Assistant)
            .and_then(|m| {
                m.tool_calls
                    .iter()
                    .rev()
                    .find(|tc| tc.status == ToolStatus::Running)
            })
    }

    pub fn push_user_message(&mut self, text: &str) {
        if self.title == "New Session" {
            let trimmed = text.trim();
            let preview: String = trimmed.chars().take(36).collect();
            self.title = if trimmed.chars().count() > 36 {
                format!("{preview}...")
            } else {
                preview
            };
        }
        self.messages.push(Message::user(text));
        self.messages.push(Message::assistant());
        self.status = SessionStatus::Running;
        self.last_error = None;
        self.updated_at = Utc::now();
    }

    pub fn push_system_message(&mut self, text: impl Into<String>) {
        self.messages.push(Message::system(text));
        self.updated_at = Utc::now();
    }

    pub fn apply_event(&mut self, event: AgentEvent) {
        self.updated_at = Utc::now();
        match event {
            AgentEvent::SessionInit {
                native_session_id,
                model,
            } => {
                if !native_session_id.is_empty() {
                    self.native_session_id = Some(native_session_id);
                }
                if let Some(m) = model
                    && !m.is_empty()
                {
                    self.model = Some(m);
                }
            }
            AgentEvent::TextDelta(delta) => {
                let msg = self.ensure_active_assistant();
                msg.content.push_str(&delta);
            }
            AgentEvent::ThinkingDelta(delta) => {
                let msg = self.ensure_active_assistant();
                msg.thinking.push_str(&delta);
            }
            AgentEvent::ToolStart {
                id,
                name,
                input_summary,
            } => {
                let msg = self.ensure_active_assistant();
                if let Some(existing) = msg.tool_calls.iter_mut().find(|t| t.id == id) {
                    existing.name = name;
                    if !input_summary.is_empty() {
                        existing.input_summary = input_summary;
                    }
                } else {
                    msg.tool_calls.push(ToolCallRecord {
                        id,
                        name,
                        input_summary,
                        output: String::new(),
                        status: ToolStatus::Running,
                    });
                }
            }
            AgentEvent::ToolUpdate { id, output_chunk } => {
                let msg = self.ensure_active_assistant();
                if let Some(tc) = msg.tool_calls.iter_mut().find(|t| t.id == id) {
                    tc.output.push_str(&output_chunk);
                }
            }
            AgentEvent::ToolEnd {
                id,
                output,
                is_error,
            } => {
                let msg = self.ensure_active_assistant();
                if let Some(tc) = msg.tool_calls.iter_mut().find(|t| t.id == id) {
                    if !output.is_empty() {
                        tc.output = output;
                    }
                    tc.status = if is_error {
                        ToolStatus::Error
                    } else {
                        ToolStatus::Success
                    };
                } else {
                    msg.tool_calls.push(ToolCallRecord {
                        id,
                        name: "tool".into(),
                        input_summary: String::new(),
                        output,
                        status: if is_error {
                            ToolStatus::Error
                        } else {
                            ToolStatus::Success
                        },
                    });
                }
            }
            AgentEvent::Usage(usage) => {
                self.usage.add(&usage);
            }
            AgentEvent::TurnComplete { final_text, usage } => {
                if let Some(text) = final_text
                    && !text.is_empty()
                {
                    let msg = self.ensure_active_assistant();
                    if msg.content.is_empty() {
                        msg.content = text;
                    }
                }
                if let Some(u) = usage {
                    self.usage.add(&u);
                }
                if let Some(msg) = self.messages.last_mut()
                    && msg.role == Role::Assistant
                {
                    for tc in &mut msg.tool_calls {
                        if tc.status == ToolStatus::Running {
                            tc.status = ToolStatus::Success;
                        }
                    }
                }
                self.status = SessionStatus::Idle;
            }
            AgentEvent::Error(err) => {
                self.status = SessionStatus::Error;
                self.last_error = Some(err.clone());
                let msg = self.ensure_active_assistant();
                if !msg.content.is_empty() {
                    msg.content.push_str("\n\n");
                }
                msg.content.push_str(&format!("[error] {err}"));
            }
        }
    }

    pub fn build_handoff_context(&self, git_summary: Option<&str>) -> String {
        let mut out = String::new();
        out.push_str("Continuing a coding session handed off from another agent.\n");
        out.push_str(&format!("Previous agent: {}\n", self.agent_id));
        out.push_str(&format!("Working directory: {}\n\n", self.cwd.display()));

        if let Some(diff) = git_summary
            && !diff.trim().is_empty()
        {
            out.push_str("## Current Git Changes\n");
            let truncated: String = diff.chars().take(4000).collect();
            out.push_str(&truncated);
            out.push_str("\n\n");
        }

        out.push_str("## Recent Conversation\n");
        let recent = self.messages.iter().rev().take(8).collect::<Vec<_>>();
        for msg in recent.into_iter().rev() {
            if msg.role == Role::System {
                continue;
            }
            let label = match msg.role {
                Role::User => "User",
                Role::Assistant => "Assistant",
                Role::System => "System",
            };
            let snippet: String = msg.content.chars().take(1500).collect();
            out.push_str(&format!("### {label}\n{snippet}\n\n"));
        }
        out.push_str("Please acknowledge the context briefly and wait for the next instruction or continue where left off.");
        out
    }

    fn ensure_active_assistant(&mut self) -> &mut Message {
        let needs_new = self
            .messages
            .last()
            .map(|m| m.role != Role::Assistant)
            .unwrap_or(true);
        if needs_new {
            self.messages.push(Message::assistant());
        }
        self.messages.last_mut().expect("assistant message exists")
    }
}
