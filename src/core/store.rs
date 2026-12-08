use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, params};
use std::path::{Path, PathBuf};

use crate::core::event::{PermissionMode, TokenUsage};
use crate::core::session::{Message, Session, SessionStatus};

#[derive(Debug, Clone)]
pub struct SessionSummary {
    pub id: String,
    pub title: String,
    pub agent_id: String,
    pub message_count: usize,
    pub updated_at: DateTime<Utc>,
}

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&self) -> Result<()> {
        self.conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                agent_id TEXT NOT NULL,
                model TEXT,
                mode TEXT NOT NULL,
                cwd TEXT NOT NULL,
                worktree_branch TEXT,
                native_session_id TEXT,
                messages_json TEXT NOT NULL,
                usage_json TEXT NOT NULL,
                message_count INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_sessions_updated ON sessions(updated_at DESC);
            ",
        )?;

        let has_message_count = {
            let mut stmt = self.conn.prepare("PRAGMA table_info(sessions)")?;
            let columns = stmt.query_map([], |row| row.get::<_, String>(1))?;
            let mut found = false;
            for column in columns {
                if column? == "message_count" {
                    found = true;
                    break;
                }
            }
            found
        };
        if !has_message_count {
            self.conn.execute_batch(
                "
                ALTER TABLE sessions ADD COLUMN message_count INTEGER NOT NULL DEFAULT 0;
                UPDATE sessions SET message_count = json_array_length(messages_json);
                ",
            )?;
        }
        Ok(())
    }

    pub fn save_session(&self, session: &Session) -> Result<()> {
        let messages_json = serde_json::to_string(&session.messages)?;
        let usage_json = serde_json::to_string(&session.usage)?;
        self.conn.execute(
            "
            INSERT INTO sessions (
                id, title, agent_id, model, mode, cwd, worktree_branch,
                native_session_id, messages_json, usage_json, message_count, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
            ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                agent_id = excluded.agent_id,
                model = excluded.model,
                mode = excluded.mode,
                cwd = excluded.cwd,
                worktree_branch = excluded.worktree_branch,
                native_session_id = excluded.native_session_id,
                messages_json = excluded.messages_json,
                usage_json = excluded.usage_json,
                message_count = excluded.message_count,
                updated_at = excluded.updated_at
            ",
            params![
                session.id,
                session.title,
                session.agent_id,
                session.model,
                session.mode.label(),
                session.cwd.to_string_lossy().to_string(),
                session.worktree_branch,
                session.native_session_id,
                messages_json,
                usage_json,
                session.messages.len() as i64,
                session.created_at.to_rfc3339(),
                session.updated_at.to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    pub fn load_session(&self, id_or_prefix: &str) -> Result<Option<Session>> {
        let pattern = format!("{id_or_prefix}%");
        let mut stmt = self.conn.prepare(
            "
            SELECT id, title, agent_id, model, mode, cwd, worktree_branch,
                   native_session_id, messages_json, usage_json, created_at, updated_at
            FROM sessions
            WHERE id = ?1 OR id LIKE ?2
            ORDER BY updated_at DESC
            LIMIT 1
            ",
        )?;
        let mut rows = stmt.query(params![id_or_prefix, pattern])?;
        if let Some(row) = rows.next()? {
            let messages_json: String = row.get(8)?;
            let usage_json: String = row.get(9)?;
            let mode_str: String = row.get(4)?;
            let cwd_str: String = row.get(5)?;
            let created_str: String = row.get(10)?;
            let updated_str: String = row.get(11)?;

            let mut messages: Vec<Message> = serde_json::from_str(&messages_json)
                .with_context(|| format!("failed to decode messages for session {id_or_prefix}"))?;
            let agent_id: String = row.get(2)?;
            for message in &mut messages {
                if message.role == crate::core::session::Role::Assistant
                    && message.agent_id.is_none()
                {
                    message.agent_id = Some(agent_id.clone());
                }
            }
            let usage: TokenUsage = serde_json::from_str(&usage_json)
                .with_context(|| format!("failed to decode usage for session {id_or_prefix}"))?;

            Ok(Some(Session {
                id: row.get(0)?,
                title: row.get(1)?,
                agent_id,
                model: row.get(3)?,
                mode: PermissionMode::parse(&mode_str).unwrap_or_default(),
                cwd: PathBuf::from(cwd_str),
                worktree_branch: row.get(6)?,
                native_session_id: row.get(7)?,
                messages,
                usage,
                created_at: DateTime::parse_from_rfc3339(&created_str)
                    .map(|d| d.with_timezone(&Utc))
                    .context("invalid session creation timestamp")?,
                updated_at: DateTime::parse_from_rfc3339(&updated_str)
                    .map(|d| d.with_timezone(&Utc))
                    .context("invalid session update timestamp")?,
                status: SessionStatus::Idle,
                last_error: None,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn list_sessions(&self, limit: usize) -> Result<Vec<SessionSummary>> {
        let mut stmt = self.conn.prepare(
            "
            SELECT id, title, agent_id, message_count, updated_at
            FROM sessions
            ORDER BY updated_at DESC
            LIMIT ?1
            ",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            let updated_str: String = row.get(4)?;
            let updated_at = DateTime::parse_from_rfc3339(&updated_str)
                .map(|d| d.with_timezone(&Utc))
                .map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        4,
                        rusqlite::types::Type::Text,
                        Box::new(e),
                    )
                })?;
            Ok(SessionSummary {
                id: row.get(0)?,
                title: row.get(1)?,
                agent_id: row.get(2)?,
                message_count: row.get::<_, i64>(3)?.max(0) as usize,
                updated_at,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item?);
        }
        Ok(out)
    }

    #[cfg(test)]
    pub fn delete_session(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM sessions WHERE id = ?1", params![id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::event::AgentEvent;

    #[test]
    fn roundtrip_session_persistence() {
        let store = Store::open_in_memory().unwrap();
        let mut session = Session::new(
            "claude",
            Some("sonnet".into()),
            PermissionMode::Auto,
            PathBuf::from("/tmp/repo"),
        );
        session.push_user_message("Fix the failing test");
        session.apply_event(AgentEvent::SessionInit {
            native_session_id: "sess_123".into(),
            model: Some("claude-sonnet-4".into()),
        });
        session.apply_event(AgentEvent::TextDelta("Done!".into()));
        session.apply_event(AgentEvent::TurnComplete {
            final_text: None,
            usage: Some(TokenUsage {
                input_tokens: 100,
                output_tokens: 50,
                cache_read_tokens: 20,
                cost_usd: Some(0.01),
            }),
        });

        store.save_session(&session).unwrap();

        let list = store.list_sessions(10).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].agent_id, "claude");
        assert_eq!(list[0].message_count, 2);

        let prefix = &session.id[..8];
        let loaded = store.load_session(prefix).unwrap().unwrap();
        assert_eq!(loaded.id, session.id);
        assert_eq!(loaded.native_session_id.as_deref(), Some("sess_123"));
        assert_eq!(loaded.messages[1].content, "Done!");
        assert_eq!(loaded.usage.total_tokens(), 150);

        store.delete_session(&session.id).unwrap();
        assert!(store.list_sessions(10).unwrap().is_empty());
    }

    #[test]
    fn summaries_use_stored_counts_and_corrupt_transcripts_are_not_silently_replaced() {
        let store = Store::open_in_memory().unwrap();
        let mut session = Session::new(
            "claude",
            None,
            PermissionMode::Auto,
            PathBuf::from("/tmp/repo"),
        );
        session.push_user_message("hello");
        store.save_session(&session).unwrap();
        store
            .conn
            .execute(
                "UPDATE sessions SET messages_json = 'not json' WHERE id = ?1",
                params![session.id],
            )
            .unwrap();

        let summaries = store.list_sessions(10).unwrap();
        assert_eq!(summaries[0].message_count, 2);
        assert!(store.load_session(&session.id).is_err());
    }
}
