use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::mpsc;

use crate::adapters::models::{ModelOption, fetch_models_for_agent, format_model_display};
use crate::adapters::{AdapterRegistry, RunningTurn, TurnRequest};
use crate::config::Config;
use crate::core::event::{AgentEvent, PermissionMode};
use crate::core::session::{Session, SessionStatus};
use crate::core::store::{SessionSummary, Store};
use crate::workspace::files::{fuzzy_match_files, list_workspace_files};
use crate::workspace::git::{GitSnapshot, collect_git_snapshot};
use crate::workspace::worktree::create_worktree;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusPane {
    Input,
    Chat,
    Diff,
}

pub enum Overlay {
    CommandPalette {
        query: String,
        selected: usize,
        items: Vec<(String, String)>,
    },
    AgentPicker {
        selected: usize,
        is_startup: bool,
    },
    ModelPicker {
        agent_id: String,
        query: String,
        models: Vec<ModelOption>,
        loading: bool,
        selected: usize,
    },
    SessionPicker {
        sessions: Vec<SessionSummary>,
        selected: usize,
    },
}

pub enum BgMessage {
    GitRefreshed {
        tab_id: String,
        snapshot: GitSnapshot,
    },
    WorktreeCreated {
        tab_id: String,
        path: PathBuf,
        branch: Option<String>,
    },
    WorktreeError {
        tab_id: String,
        error: String,
    },
    FilesIndexed {
        tab_id: String,
        files: Vec<String>,
    },
    ModelsLoaded {
        agent_id: String,
        models: Vec<ModelOption>,
    },
}

pub struct SessionTab {
    pub session: Session,
    pub running: Option<RunningTurn>,
    pub turn_started_at: Option<Instant>,
    pub worktree_pending: bool,
    pub git: GitSnapshot,
    pub chat_scroll: usize,
    pub auto_scroll: bool,
    pub diff_selected_file: usize,
    pub diff_scroll: usize,
    pub workspace_files: Vec<String>,
    draft: String,
    draft_cursor: usize,
}

impl SessionTab {
    pub fn new(session: Session) -> Self {
        Self {
            session,
            running: None,
            turn_started_at: None,
            worktree_pending: false,
            git: GitSnapshot::default(),
            chat_scroll: 0,
            auto_scroll: true,
            diff_selected_file: 0,
            diff_scroll: 0,
            workspace_files: Vec::new(),
            draft: String::new(),
            draft_cursor: 0,
        }
    }
}

const SLASH_COMMANDS: &[(&str, &str)] = &[
    (
        "/agent <id>",
        "Switch active agent (claude, codex, cursor, grok, agy, opencode, pi)",
    ),
    ("/model [name]", "Pick or set model for the active agent"),
    ("/new [agent]", "Open a new concurrent session tab"),
    (
        "/handoff <agent>",
        "Hand off context & git diff to another agent in a new tab",
    ),
    (
        "/worktree <name>",
        "Create & switch tab to an isolated git worktree",
    ),
    ("/diff", "Toggle live git diff viewer panel"),
    ("/resume", "Open saved session picker"),
    ("/agents", "Open detected local agents picker"),
    (
        "/mode <mode>",
        "Set permission mode (auto, accept-edits, plan, default)",
    ),
    ("/clear", "Clear current session transcript"),
    ("/help", "Show available commands and shortcuts"),
    ("/quit", "Exit opgyre"),
];

pub struct App {
    pub config: Config,
    pub registry: Arc<AdapterRegistry>,
    pub store: Store,
    pub tabs: Vec<SessionTab>,
    pub active_tab: usize,
    pub focus: FocusPane,
    pub show_diff: bool,
    pub show_thinking: bool,
    pub expand_tools: bool,
    pub input: String,
    pub cursor: usize,
    pub history: Vec<String>,
    pub history_idx: Option<usize>,
    pub completions: Vec<String>,
    pub completion_idx: usize,
    pub model_cache: HashMap<String, Vec<ModelOption>>,
    pub overlay: Option<Overlay>,
    pub notice: Option<String>,
    pub tick: u64,
    pub should_quit: bool,
    pub bg_tx: mpsc::UnboundedSender<BgMessage>,
    pub bg_rx: mpsc::UnboundedReceiver<BgMessage>,
}

impl App {
    pub fn new(
        config: Config,
        registry: Arc<AdapterRegistry>,
        store: Store,
        cwd: PathBuf,
        initial_agent: Option<String>,
        initial_model: Option<String>,
        resumed_session: Option<Session>,
    ) -> Self {
        let (bg_tx, bg_rx) = mpsc::unbounded_channel();

        let default_mode = config.default_mode.unwrap_or(PermissionMode::Auto);
        let show_startup_picker =
            resumed_session.is_none() && initial_agent.is_none() && config.default_agent.is_none();

        let first_session = if let Some(mut sess) = resumed_session {
            if let Some(agent_id) = initial_agent {
                sess.agent_id = agent_id;
                sess.native_session_id = None;
                sess.model = None;
            }
            if let Some(model) = initial_model {
                sess.model = Some(model);
            }
            sess
        } else {
            let agent_id = initial_agent
                .or_else(|| {
                    registry
                        .default_adapter(config.default_agent.as_deref(), &config.agent_priority)
                        .map(|a| a.id().to_string())
                })
                .unwrap_or_else(|| "claude".to_string());
            let model = initial_model.or_else(|| config.default_model.clone());
            Session::new(agent_id, model, default_mode, cwd.clone())
        };

        let first_tab_id = first_session.id.clone();
        let first_cwd = first_session.cwd.clone();
        let initial_overlay = if show_startup_picker {
            let selected = registry
                .all()
                .iter()
                .position(|a| a.id() == first_session.agent_id)
                .unwrap_or(0);
            Some(Overlay::AgentPicker {
                selected,
                is_startup: true,
            })
        } else {
            None
        };

        let app = Self {
            config,
            registry,
            store,
            tabs: vec![SessionTab::new(first_session)],
            active_tab: 0,
            focus: FocusPane::Input,
            show_diff: false,
            show_thinking: false,
            expand_tools: false,
            input: String::new(),
            cursor: 0,
            history: Vec::new(),
            history_idx: None,
            completions: Vec::new(),
            completion_idx: 0,
            model_cache: HashMap::new(),
            overlay: initial_overlay,
            notice: None,
            tick: 0,
            should_quit: false,
            bg_tx,
            bg_rx,
        };

        app.spawn_git_refresh(first_tab_id.clone(), first_cwd.clone());
        app.spawn_file_index(first_tab_id, first_cwd);
        app
    }

    pub fn active_tab_ref(&self) -> &SessionTab {
        &self.tabs[self.active_tab]
    }

    pub fn active_tab_mut(&mut self) -> &mut SessionTab {
        &mut self.tabs[self.active_tab]
    }

    pub fn spawn_git_refresh(&self, tab_id: String, cwd: PathBuf) {
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let snapshot = collect_git_snapshot(&cwd).await;
            let _ = tx.send(BgMessage::GitRefreshed { tab_id, snapshot });
        });
    }

    pub fn spawn_file_index(&self, tab_id: String, cwd: PathBuf) {
        let tx = self.bg_tx.clone();
        tokio::task::spawn_blocking(move || {
            let files = list_workspace_files(&cwd, 5000);
            let _ = tx.send(BgMessage::FilesIndexed { tab_id, files });
        });
    }

    pub fn apply_background(&mut self, msg: BgMessage) {
        match msg {
            BgMessage::GitRefreshed { tab_id, snapshot } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.session.id == tab_id) {
                    tab.git = snapshot;
                    if tab.diff_selected_file >= tab.git.files.len() {
                        tab.diff_selected_file = 0;
                    }
                }
            }
            BgMessage::WorktreeCreated {
                tab_id,
                path,
                branch,
            } => {
                let mut switched = false;
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.session.id == tab_id) {
                    tab.worktree_pending = false;
                    tab.session.cwd = path.clone();
                    tab.session.worktree_branch = branch.clone();
                    tab.session.native_session_id = None;
                    tab.session.push_system_message(format!(
                        "Switched tab to isolated git worktree: {} ({})",
                        path.display(),
                        branch.as_deref().unwrap_or("detached")
                    ));
                    let _ = self.store.save_session(&tab.session);
                    self.notice = Some(format!("Worktree ready: {}", path.display()));
                    switched = true;
                }
                if switched {
                    self.spawn_git_refresh(tab_id.clone(), path.clone());
                    self.spawn_file_index(tab_id, path);
                }
            }
            BgMessage::WorktreeError { tab_id, error } => {
                self.notice = Some(error.clone());
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.session.id == tab_id) {
                    tab.worktree_pending = false;
                    tab.session
                        .push_system_message(format!("Worktree error: {error}"));
                }
            }
            BgMessage::FilesIndexed { tab_id, files } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.session.id == tab_id) {
                    tab.workspace_files = files;
                }
            }
            BgMessage::ModelsLoaded { agent_id, models } => {
                self.model_cache.insert(agent_id.clone(), models.clone());
                if let Some(Overlay::ModelPicker {
                    agent_id: open_id,
                    models: open_models,
                    loading,
                    selected,
                    ..
                }) = &mut self.overlay
                    && *open_id == agent_id
                {
                    *open_models = models;
                    *loading = false;
                    *selected = 0;
                }
            }
        }
    }

    pub fn poll_background(&mut self) {
        while let Ok(msg) = self.bg_rx.try_recv() {
            self.apply_background(msg);
        }
        let mut completed_tabs: Vec<(String, PathBuf)> = Vec::new();
        for tab in &mut self.tabs {
            let mut finished = false;
            if let Some(running) = &mut tab.running {
                loop {
                    let ev = match running.rx.try_recv() {
                        Ok(ev) => ev,
                        Err(mpsc::error::TryRecvError::Empty) => break,
                        Err(mpsc::error::TryRecvError::Disconnected) => {
                            if !finished {
                                if tab.session.status != SessionStatus::Error {
                                    tab.session.apply_event(AgentEvent::Error(
                                        "Provider disconnected before completing the turn".into(),
                                    ));
                                }
                                tab.session.apply_event(AgentEvent::TurnComplete {
                                    final_text: None,
                                    usage: None,
                                });
                                finished = true;
                            }
                            break;
                        }
                    };
                    if matches!(ev, AgentEvent::TurnComplete { .. } | AgentEvent::Error(_)) {
                        tab.turn_started_at = None;
                    }
                    if matches!(ev, AgentEvent::TurnComplete { .. }) {
                        finished = true;
                    }
                    tab.session.apply_event(ev);
                }
            }
            if finished {
                tab.running = None;
                tab.turn_started_at = None;
                let _ = self.store.save_session(&tab.session);
                completed_tabs.push((tab.session.id.clone(), tab.session.cwd.clone()));
            }
        }

        for (tid, cwd) in completed_tabs {
            self.spawn_git_refresh(tid, cwd);
        }
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent) {
        match mouse.kind {
            MouseEventKind::ScrollUp => {
                if self.focus == FocusPane::Diff && self.show_diff {
                    let tab = self.active_tab_mut();
                    tab.diff_scroll = tab.diff_scroll.saturating_sub(3);
                } else {
                    let tab = self.active_tab_mut();
                    tab.auto_scroll = false;
                    tab.chat_scroll = tab.chat_scroll.saturating_add(3);
                }
            }
            MouseEventKind::ScrollDown => {
                if self.focus == FocusPane::Diff && self.show_diff {
                    let tab = self.active_tab_mut();
                    tab.diff_scroll = tab.diff_scroll.saturating_add(3);
                } else {
                    let tab = self.active_tab_mut();
                    tab.chat_scroll = tab.chat_scroll.saturating_sub(3);
                }
            }
            _ => {}
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        self.notice = None;

        if self.overlay.is_some() {
            self.handle_overlay_key(key);
            return;
        }

        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('q') => {
                    self.should_quit = true;
                    return;
                }
                KeyCode::Char('c') => {
                    if self.active_tab_ref().running.is_some() {
                        self.cancel_active_turn();
                    } else if !self.input.is_empty() {
                        self.input.clear();
                        self.cursor = 0;
                        self.completions.clear();
                    } else {
                        self.should_quit = true;
                    }
                    return;
                }
                KeyCode::Char('k') => {
                    self.open_command_palette();
                    return;
                }
                KeyCode::Char('a') => {
                    self.open_agent_picker();
                    return;
                }
                KeyCode::Char('d') => {
                    self.show_diff = !self.show_diff;
                    if self.show_diff {
                        let tid = self.active_tab_ref().session.id.clone();
                        let cwd = self.active_tab_ref().session.cwd.clone();
                        self.spawn_git_refresh(tid, cwd);
                    } else if self.focus == FocusPane::Diff {
                        self.focus = FocusPane::Input;
                    }
                    return;
                }
                KeyCode::Char('t') => {
                    self.new_tab(None);
                    return;
                }
                KeyCode::Char('w') => {
                    self.close_active_tab();
                    return;
                }
                KeyCode::Char('o') => {
                    self.expand_tools = !self.expand_tools;
                    self.show_thinking = !self.show_thinking;
                    self.notice = Some(if self.expand_tools {
                        "Expanded thinking & tool outputs".into()
                    } else {
                        "Collapsed thinking & tool outputs".into()
                    });
                    return;
                }
                KeyCode::Char(c) if c.is_ascii_digit() && c != '0' => {
                    let idx = (c as u8 - b'1') as usize;
                    if idx < self.tabs.len() {
                        self.select_tab(idx);
                    }
                    return;
                }
                _ => {}
            }
        }

        if key.modifiers.contains(KeyModifiers::ALT) {
            match key.code {
                KeyCode::Left => {
                    if self.active_tab > 0 {
                        self.select_tab(self.active_tab - 1);
                    }
                    return;
                }
                KeyCode::Right => {
                    if self.active_tab + 1 < self.tabs.len() {
                        self.select_tab(self.active_tab + 1);
                    }
                    return;
                }
                KeyCode::Enter => {
                    if self.focus == FocusPane::Input {
                        self.insert_char('\n');
                    }
                    return;
                }
                _ => {}
            }
        }

        match key.code {
            KeyCode::BackTab => {
                let next = self.active_tab_ref().session.mode.next();
                self.active_tab_mut().session.mode = next;
                self.notice = Some(format!("Permission mode: {next}"));
                return;
            }
            KeyCode::Esc => {
                if !self.completions.is_empty() {
                    self.completions.clear();
                } else if self.active_tab_ref().running.is_some() {
                    self.cancel_active_turn();
                } else if self.focus != FocusPane::Input {
                    self.focus = FocusPane::Input;
                }
                return;
            }
            KeyCode::Tab => {
                if self.focus == FocusPane::Input && !self.completions.is_empty() {
                    self.accept_completion();
                    return;
                }
                self.focus = match self.focus {
                    FocusPane::Input => FocusPane::Chat,
                    FocusPane::Chat => {
                        if self.show_diff {
                            FocusPane::Diff
                        } else {
                            FocusPane::Input
                        }
                    }
                    FocusPane::Diff => FocusPane::Input,
                };
                return;
            }
            KeyCode::PageUp => {
                let tab = self.active_tab_mut();
                tab.auto_scroll = false;
                tab.chat_scroll = tab.chat_scroll.saturating_add(12);
                return;
            }
            KeyCode::PageDown => {
                let tab = self.active_tab_mut();
                tab.chat_scroll = tab.chat_scroll.saturating_sub(12);
                return;
            }
            _ => {}
        }

        match self.focus {
            FocusPane::Input => self.handle_input_key(key),
            FocusPane::Chat => self.handle_chat_key(key),
            FocusPane::Diff => self.handle_diff_key(key),
        }
    }

    fn handle_input_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Enter => {
                let exact_slash = self.input.starts_with('/')
                    && SLASH_COMMANDS
                        .iter()
                        .any(|(c, _)| c.split_whitespace().next() == Some(self.input.trim()));
                if key.modifiers.contains(KeyModifiers::SHIFT) {
                    self.insert_char('\n');
                } else if !exact_slash
                    && !self.completions.is_empty()
                    && self.input.starts_with('/')
                    && !self.input.contains(' ')
                {
                    self.accept_completion();
                } else {
                    self.submit_input();
                }
            }
            KeyCode::Backspace => {
                if self.cursor > 0 {
                    let prev = prev_char_boundary(&self.input, self.cursor);
                    self.input.drain(prev..self.cursor);
                    self.cursor = prev;
                    self.refresh_completions();
                }
            }
            KeyCode::Delete => {
                if self.cursor < self.input.len() {
                    let next = next_char_boundary(&self.input, self.cursor);
                    self.input.drain(self.cursor..next);
                    self.refresh_completions();
                }
            }
            KeyCode::Left => {
                if self.cursor > 0 {
                    self.cursor = prev_char_boundary(&self.input, self.cursor);
                }
            }
            KeyCode::Right => {
                if self.cursor < self.input.len() {
                    self.cursor = next_char_boundary(&self.input, self.cursor);
                }
            }
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.input.len(),
            KeyCode::Up => {
                if !self.completions.is_empty() {
                    self.completion_idx = self.completion_idx.saturating_sub(1);
                } else if !self.history.is_empty() {
                    let next = match self.history_idx {
                        None => self.history.len() - 1,
                        Some(i) => i.saturating_sub(1),
                    };
                    self.history_idx = Some(next);
                    self.input = self.history[next].clone();
                    self.cursor = self.input.len();
                }
            }
            KeyCode::Down => {
                if !self.completions.is_empty() {
                    if self.completion_idx + 1 < self.completions.len().min(8) {
                        self.completion_idx += 1;
                    }
                } else if let Some(i) = self.history_idx {
                    if i + 1 < self.history.len() {
                        self.history_idx = Some(i + 1);
                        self.input = self.history[i + 1].clone();
                        self.cursor = self.input.len();
                    } else {
                        self.history_idx = None;
                        self.input.clear();
                        self.cursor = 0;
                    }
                }
            }
            KeyCode::Char(c) => {
                self.insert_char(c);
            }
            _ => {}
        }
    }

    fn handle_chat_key(&mut self, key: KeyEvent) {
        let tab = self.active_tab_mut();
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                tab.chat_scroll = tab.chat_scroll.saturating_sub(2);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                tab.auto_scroll = false;
                tab.chat_scroll = tab.chat_scroll.saturating_add(2);
            }
            KeyCode::Char('G') => {
                tab.auto_scroll = true;
                tab.chat_scroll = 0;
            }
            KeyCode::Char('g') => {
                tab.auto_scroll = false;
                tab.chat_scroll = usize::MAX;
            }
            KeyCode::Char('i') => {
                self.focus = FocusPane::Input;
            }
            _ => {}
        }
    }

    fn handle_diff_key(&mut self, key: KeyEvent) {
        let tab = self.active_tab_mut();
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                if tab.diff_selected_file + 1 < tab.git.files.len() {
                    tab.diff_selected_file += 1;
                    tab.diff_scroll = 0;
                }
            }
            KeyCode::Char('k') | KeyCode::Up => {
                if tab.diff_selected_file > 0 {
                    tab.diff_selected_file -= 1;
                    tab.diff_scroll = 0;
                }
            }
            KeyCode::Char('J') => {
                tab.diff_scroll = tab.diff_scroll.saturating_add(4);
            }
            KeyCode::Char('K') => {
                tab.diff_scroll = tab.diff_scroll.saturating_sub(4);
            }
            KeyCode::Char('r') => {
                let tid = tab.session.id.clone();
                let cwd = tab.session.cwd.clone();
                self.spawn_git_refresh(tid, cwd);
            }
            KeyCode::Char('i') => {
                self.focus = FocusPane::Input;
            }
            _ => {}
        }
    }

    fn handle_overlay_key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Esc {
            self.overlay = None;
            return;
        }

        let mut action: Option<String> = None;
        let mut selected_agent: Option<(String, bool)> = None;
        let mut selected_model: Option<Option<String>> = None;
        let mut refresh_models_for: Option<String> = None;
        let mut selected_session_id: Option<String> = None;

        match &mut self.overlay {
            Some(Overlay::CommandPalette {
                query,
                selected,
                items,
            }) => match key.code {
                KeyCode::Up => *selected = selected.saturating_sub(1),
                KeyCode::Down => {
                    if *selected + 1 < items.len() {
                        *selected += 1;
                    }
                }
                KeyCode::Enter => {
                    if let Some((cmd, _)) = items.get(*selected) {
                        action = Some(cmd.clone());
                    }
                }
                KeyCode::Backspace => {
                    query.pop();
                    *items = filter_palette(query);
                    *selected = 0;
                }
                KeyCode::Char(c) => {
                    query.push(c);
                    *items = filter_palette(query);
                    *selected = 0;
                }
                _ => {}
            },
            Some(Overlay::AgentPicker {
                selected,
                is_startup,
            }) => {
                let count = self.registry.all().len();
                match key.code {
                    KeyCode::Up | KeyCode::Char('k') => *selected = selected.saturating_sub(1),
                    KeyCode::Down | KeyCode::Char('j') => {
                        if *selected + 1 < count {
                            *selected += 1;
                        }
                    }
                    KeyCode::Enter => {
                        if let Some(adapter) = self.registry.all().get(*selected) {
                            selected_agent = Some((adapter.id().to_string(), *is_startup));
                        }
                    }
                    _ => {}
                }
            }
            Some(Overlay::ModelPicker {
                agent_id,
                query,
                models,
                loading,
                selected,
            }) => {
                if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('r') {
                    *loading = true;
                    models.clear();
                    *selected = 0;
                    refresh_models_for = Some(agent_id.clone());
                } else {
                    let filtered = filter_models(models, query);
                    match key.code {
                        KeyCode::Up => *selected = selected.saturating_sub(1),
                        KeyCode::Down => {
                            if *selected + 1 < filtered.len() {
                                *selected += 1;
                            }
                        }
                        KeyCode::PageUp => *selected = selected.saturating_sub(10),
                        KeyCode::PageDown => {
                            if !filtered.is_empty() {
                                *selected = (*selected + 10).min(filtered.len() - 1);
                            }
                        }
                        KeyCode::Enter => {
                            if let Some(choice) = filtered.get(*selected) {
                                if choice.id.is_empty() {
                                    selected_model = Some(None);
                                } else {
                                    selected_model = Some(Some(choice.id.clone()));
                                }
                            } else if !query.trim().is_empty() {
                                selected_model = Some(Some(query.trim().to_string()));
                            }
                        }
                        KeyCode::Backspace => {
                            query.pop();
                            *selected = 0;
                        }
                        KeyCode::Char(c) => {
                            query.push(c);
                            *selected = 0;
                        }
                        _ => {}
                    }
                }
            }
            Some(Overlay::SessionPicker { sessions, selected }) => match key.code {
                KeyCode::Up | KeyCode::Char('k') => *selected = selected.saturating_sub(1),
                KeyCode::Down | KeyCode::Char('j') => {
                    if *selected + 1 < sessions.len() {
                        *selected += 1;
                    }
                }
                KeyCode::Enter => {
                    if let Some(s) = sessions.get(*selected) {
                        selected_session_id = Some(s.id.clone());
                    }
                }
                _ => {}
            },
            None => {}
        }

        if let Some(aid) = refresh_models_for {
            self.model_cache.remove(&aid);
            self.spawn_model_fetch(aid);
        } else if let Some(cmd) = action {
            self.overlay = None;
            let base = cmd.split_whitespace().next().unwrap_or(&cmd);
            if cmd.contains('<') {
                self.input = format!("{base} ");
                self.cursor = self.input.len();
                self.focus = FocusPane::Input;
            } else {
                self.execute_slash_command(base);
            }
        } else if let Some((agent_id, is_startup)) = selected_agent {
            self.overlay = None;
            if is_startup {
                self.select_startup_agent(&agent_id);
            } else {
                self.switch_agent(&agent_id);
            }
        } else if let Some(model_choice) = selected_model {
            self.overlay = None;
            match model_choice {
                Some(m) => {
                    let display = format_model_display(&m);
                    self.active_tab_mut().session.model = Some(m);
                    self.notice = Some(format!("Model set to {display}"));
                }
                None => {
                    self.active_tab_mut().session.model = None;
                    self.notice = Some("Reset model to provider default".into());
                }
            }
        } else if let Some(sid) = selected_session_id {
            self.overlay = None;
            if let Some(index) = self.tabs.iter().position(|tab| tab.session.id == sid) {
                self.select_tab(index);
                return;
            }
            match self.store.load_session(&sid) {
                Ok(Some(sess)) => {
                    let tid = sess.id.clone();
                    let cwd = sess.cwd.clone();
                    self.tabs.push(SessionTab::new(sess));
                    self.select_tab(self.tabs.len() - 1);
                    self.spawn_git_refresh(tid.clone(), cwd.clone());
                    self.spawn_file_index(tid, cwd);
                }
                Ok(None) => self.notice = Some("Saved session no longer exists".into()),
                Err(error) => self.notice = Some(format!("Failed to load session: {error}")),
            }
        }
    }

    pub fn paste(&mut self, text: &str) {
        if self.overlay.is_none() && self.focus == FocusPane::Input {
            let text = text.replace("\r\n", "\n").replace('\r', "\n");
            self.input.insert_str(self.cursor, &text);
            self.cursor += text.len();
            self.refresh_completions();
        }
    }

    fn insert_char(&mut self, c: char) {
        self.input.insert(self.cursor, c);
        self.cursor += c.len_utf8();
        self.refresh_completions();
    }

    fn refresh_completions(&mut self) {
        self.completions.clear();
        self.completion_idx = 0;

        if self.input.starts_with('/') && !self.input.contains(' ') {
            let q = self.input.to_ascii_lowercase();
            self.completions = SLASH_COMMANDS
                .iter()
                .filter(|(cmd, _)| cmd.starts_with(&q))
                .map(|(cmd, desc)| format!("{cmd}  — {desc}"))
                .collect();
            return;
        }

        let before = &self.input[..self.cursor.min(self.input.len())];
        if let Some(at_pos) = before.rfind('@') {
            let valid_start = at_pos == 0
                || before[..at_pos]
                    .chars()
                    .last()
                    .is_some_and(|c| c.is_whitespace());
            if valid_start {
                let query = &before[at_pos + 1..];
                if !query.contains(char::is_whitespace) {
                    self.completions =
                        fuzzy_match_files(&self.active_tab_ref().workspace_files, query, 8)
                            .into_iter()
                            .map(|f| format!("@{f}"))
                            .collect();
                }
            }
        }
    }

    fn accept_completion(&mut self) {
        let Some(chosen) = self.completions.get(self.completion_idx).cloned() else {
            return;
        };
        if chosen.starts_with('/') {
            let cmd = chosen.split_whitespace().next().unwrap_or(&chosen);
            self.input = format!("{cmd} ");
            self.cursor = self.input.len();
        } else if chosen.starts_with('@') {
            let before = &self.input[..self.cursor.min(self.input.len())];
            if let Some(at_pos) = before.rfind('@') {
                let after = self.input[self.cursor..].to_string();
                self.input.truncate(at_pos);
                self.input.push_str(&chosen);
                self.input.push(' ');
                self.cursor = self.input.len();
                self.input.push_str(&after);
            }
        }
        self.completions.clear();
        self.completion_idx = 0;
    }

    fn submit_input(&mut self) {
        let prompt = self.input.trim().to_string();
        if prompt.is_empty() {
            return;
        }
        if !prompt.starts_with('/') && !self.send_prompt(prompt.clone()) {
            return;
        }
        self.input.clear();
        self.cursor = 0;
        self.completions.clear();
        self.history.push(prompt.clone());
        self.history_idx = None;

        if prompt.starts_with('/') {
            self.execute_slash_command(&prompt);
        }
    }

    fn send_prompt(&mut self, prompt: String) -> bool {
        if self.active_tab_ref().running.is_some() {
            self.notice = Some("Agent is busy — press Esc to cancel first".into());
            return false;
        }
        if self.active_tab_ref().worktree_pending {
            self.notice = Some("Wait for the worktree to finish being created".into());
            return false;
        }

        let agent_id = self.active_tab_ref().session.agent_id.clone();
        let Some(adapter) = self.registry.get(&agent_id) else {
            self.active_tab_mut()
                .session
                .push_system_message(format!("Unknown agent '{agent_id}'. Use /agent to switch."));
            return false;
        };

        if !adapter.info().available {
            self.active_tab_mut().session.push_system_message(format!(
                "Agent '{}' ({}) is not installed on PATH. Press Ctrl+A to pick an available agent.",
                adapter.id(),
                adapter.info().binary_path.display()
            ));
            return false;
        }

        let override_cfg = self.config.agent_overrides.get(&agent_id).cloned();
        let tab = self.active_tab_mut();
        tab.session.push_user_message(&prompt);
        tab.auto_scroll = true;

        let req = TurnRequest {
            prompt,
            cwd: tab.session.cwd.clone(),
            model: tab
                .session
                .model
                .clone()
                .or_else(|| override_cfg.as_ref().and_then(|o| o.model.clone())),
            mode: tab.session.mode,
            native_session_id: tab.session.native_session_id.clone(),
            extra_args: override_cfg
                .as_ref()
                .map(|o| o.extra_args.clone())
                .unwrap_or_default(),
            env: override_cfg.map(|o| o.env).unwrap_or_else(HashMap::new),
        };

        tab.running = Some(adapter.spawn_turn(req));
        tab.turn_started_at = Some(Instant::now());
        let _ = self.store.save_session(&self.tabs[self.active_tab].session);
        true
    }

    fn cancel_active_turn(&mut self) {
        let tab = &mut self.tabs[self.active_tab];
        if let Some(running) = &mut tab.running {
            running.cancel();
        }
        tab.running = None;
        tab.turn_started_at = None;
        tab.session.status = SessionStatus::Idle;
        if tab.session.messages.last().is_some_and(|message| {
            message.role == crate::core::session::Role::Assistant
                && message.content.is_empty()
                && message.thinking.is_empty()
                && message.tool_calls.is_empty()
        }) {
            tab.session.messages.pop();
        }
        tab.session.push_system_message("Turn cancelled by user");
        if let Err(error) = self.store.save_session(&tab.session) {
            self.notice = Some(format!("Failed to save cancelled turn: {error}"));
        } else {
            self.notice = Some("Cancelled active turn".into());
        }
    }

    fn execute_slash_command(&mut self, raw: &str) {
        let mut parts = raw.splitn(2, ' ');
        let cmd = parts.next().unwrap_or("").trim();
        let arg = parts.next().unwrap_or("").trim();

        match cmd {
            "/quit" | "/q" | "/exit" => self.should_quit = true,
            "/agents" => self.open_agent_picker(),
            "/agent" => {
                if arg.is_empty() {
                    self.open_agent_picker();
                } else {
                    self.switch_agent(arg);
                }
            }
            "/model" => {
                if arg.is_empty() {
                    self.open_model_picker();
                } else if arg.eq_ignore_ascii_case("default") || arg.eq_ignore_ascii_case("reset") {
                    self.active_tab_mut().session.model = None;
                    self.notice = Some("Reset model to provider default".into());
                } else {
                    let display = format_model_display(arg);
                    self.active_tab_mut().session.model = Some(arg.to_string());
                    self.notice = Some(format!("Model set to {display}"));
                }
            }
            "/new" => {
                let target = if arg.is_empty() {
                    None
                } else {
                    Some(arg.to_string())
                };
                self.new_tab(target);
            }
            "/handoff" => {
                if arg.is_empty() {
                    self.active_tab_mut()
                        .session
                        .push_system_message("Usage: /handoff <agent_id>");
                    return;
                }
                let git_summary = if self.active_tab_ref().git.raw_diff.is_empty() {
                    None
                } else {
                    Some(self.active_tab_ref().git.raw_diff.clone())
                };
                let ctx = self
                    .active_tab_ref()
                    .session
                    .build_handoff_context(git_summary.as_deref());
                if self.new_tab(Some(arg.to_string())) {
                    self.send_prompt(ctx);
                }
            }
            "/worktree" | "/wt" => {
                if self.active_tab_ref().running.is_some() || self.active_tab_ref().worktree_pending
                {
                    self.notice =
                        Some("Wait for the active turn or worktree operation to finish".into());
                    return;
                }
                if arg.is_empty() {
                    self.active_tab_mut()
                        .session
                        .push_system_message("Usage: /worktree <name>");
                    return;
                }
                let tab_id = self.active_tab_ref().session.id.clone();
                let cwd = self.active_tab_ref().session.cwd.clone();
                let name = arg.to_string();
                let tx = self.bg_tx.clone();
                self.active_tab_mut().worktree_pending = true;
                self.notice = Some(format!("Creating worktree '{name}'..."));
                tokio::spawn(async move {
                    match create_worktree(&cwd, &name).await {
                        Ok(wt) => {
                            let _ = tx.send(BgMessage::WorktreeCreated {
                                tab_id,
                                path: wt.path,
                                branch: wt.branch,
                            });
                        }
                        Err(e) => {
                            let _ = tx.send(BgMessage::WorktreeError {
                                tab_id,
                                error: e.to_string(),
                            });
                        }
                    }
                });
            }
            "/diff" => {
                self.show_diff = !self.show_diff;
                if self.show_diff {
                    let tid = self.active_tab_ref().session.id.clone();
                    let cwd = self.active_tab_ref().session.cwd.clone();
                    self.spawn_git_refresh(tid, cwd);
                }
            }
            "/resume" => match self.store.list_sessions(30) {
                Ok(sessions) => {
                    self.overlay = Some(Overlay::SessionPicker {
                        sessions,
                        selected: 0,
                    });
                }
                Err(error) => self.notice = Some(format!("Failed to list sessions: {error}")),
            },
            "/mode" => {
                if let Some(m) = PermissionMode::parse(arg) {
                    self.active_tab_mut().session.mode = m;
                    self.notice = Some(format!("Permission mode: {m}"));
                } else {
                    self.active_tab_mut().session.push_system_message(
                        "Modes: auto | accept-edits | plan | default (or press Shift+Tab)",
                    );
                }
            }
            "/clear" => {
                if self.active_tab_ref().running.is_some() {
                    self.notice = Some("Cancel the active turn before clearing it".into());
                    return;
                }
                let tab = self.active_tab_mut();
                tab.session.messages.clear();
                tab.session.native_session_id = None;
                tab.session.title = "New Session".into();
                tab.chat_scroll = 0;
                tab.auto_scroll = true;
            }
            "/help" => {
                let mut help = String::from("Commands:\n");
                for (c, d) in SLASH_COMMANDS {
                    help.push_str(&format!("  {c:<18} {d}\n"));
                }
                self.active_tab_mut().session.push_system_message(help);
            }
            _ => {
                self.active_tab_mut().session.push_system_message(format!(
                    "Unknown command '{cmd}'. Type /help for options."
                ));
            }
        }
    }

    fn select_startup_agent(&mut self, agent_id: &str) {
        let Some(adapter) = self.registry.get(agent_id) else {
            self.notice = Some(format!("Agent '{agent_id}' not found"));
            return;
        };
        if !adapter.info().available {
            self.notice = Some(format!("Agent '{agent_id}' is not installed on PATH"));
            return;
        }
        let tab = self.active_tab_mut();
        if tab.session.agent_id != adapter.id() {
            tab.session.agent_id = adapter.id().to_string();
            tab.session.native_session_id = None;
            tab.session.model = None;
        }
        self.notice = Some(format!("Ready with {}", adapter.name()));
    }

    fn switch_agent(&mut self, agent_id: &str) {
        if self.active_tab_ref().running.is_some() {
            self.notice = Some("Cancel the active turn before switching agents".into());
            return;
        }
        let Some(adapter) = self.registry.get(agent_id) else {
            self.notice = Some(format!("Agent '{agent_id}' not found"));
            return;
        };
        if !adapter.info().available {
            self.notice = Some(format!("Agent '{agent_id}' is not installed on PATH"));
            return;
        }
        let tab = self.active_tab_mut();
        if tab.session.agent_id != adapter.id() {
            tab.session.agent_id = adapter.id().to_string();
            tab.session.native_session_id = None;
            tab.session.model = None;
            tab.session.push_system_message(format!(
                "Switched agent to {} ({})",
                adapter.name(),
                adapter.id()
            ));
        }
        self.notice = Some(format!("Active agent: {}", adapter.name()));
    }

    fn select_tab(&mut self, index: usize) {
        if index == self.active_tab {
            return;
        }
        self.tabs[self.active_tab].draft = std::mem::take(&mut self.input);
        self.tabs[self.active_tab].draft_cursor = self.cursor;
        self.active_tab = index;
        self.input = std::mem::take(&mut self.tabs[index].draft);
        self.cursor = self.tabs[index].draft_cursor;
        self.history_idx = None;
        self.refresh_completions();
    }

    fn new_tab(&mut self, agent_override: Option<String>) -> bool {
        let cwd = self.active_tab_ref().session.cwd.clone();
        let mode = self.active_tab_ref().session.mode;
        let agent_id = match agent_override {
            Some(id) => match self.registry.get(&id) {
                Some(adapter) if adapter.info().available => adapter.id().to_string(),
                _ => {
                    self.notice = Some(format!("Agent '{id}' is not available"));
                    return false;
                }
            },
            None => self.active_tab_ref().session.agent_id.clone(),
        };

        let sess = Session::new(
            agent_id,
            self.config.default_model.clone(),
            mode,
            cwd.clone(),
        );
        let tid = sess.id.clone();
        self.tabs.push(SessionTab::new(sess));
        self.select_tab(self.tabs.len() - 1);
        self.spawn_git_refresh(tid.clone(), cwd.clone());
        self.spawn_file_index(tid, cwd);
        true
    }

    fn close_active_tab(&mut self) {
        if self.tabs.len() <= 1 {
            self.notice = Some("Cannot close last tab (Ctrl+Q to quit)".into());
            return;
        }
        if let Some(running) = &mut self.tabs[self.active_tab].running {
            running.cancel();
        }
        if let Err(error) = self.store.save_session(&self.tabs[self.active_tab].session) {
            self.notice = Some(format!("Failed to save closed session: {error}"));
            return;
        }
        let closed = self.active_tab;
        let next = if closed + 1 < self.tabs.len() {
            closed + 1
        } else {
            closed - 1
        };
        self.select_tab(next);
        self.tabs.remove(closed);
        self.active_tab = next.min(closed);
    }

    fn open_command_palette(&mut self) {
        self.overlay = Some(Overlay::CommandPalette {
            query: String::new(),
            selected: 0,
            items: filter_palette(""),
        });
    }

    fn open_agent_picker(&mut self) {
        let cur_id = &self.active_tab_ref().session.agent_id;
        let selected = self
            .registry
            .all()
            .iter()
            .position(|a| a.id() == cur_id)
            .unwrap_or(0);
        self.overlay = Some(Overlay::AgentPicker {
            selected,
            is_startup: false,
        });
    }

    fn open_model_picker(&mut self) {
        let agent_id = self.active_tab_ref().session.agent_id.clone();
        if let Some(cached) = self.model_cache.get(&agent_id).cloned() {
            let cur_model = self.active_tab_ref().session.model.as_deref().unwrap_or("");
            let selected = cached.iter().position(|m| m.id == cur_model).unwrap_or(0);
            self.overlay = Some(Overlay::ModelPicker {
                agent_id,
                query: String::new(),
                models: cached,
                loading: false,
                selected,
            });
            return;
        }

        self.overlay = Some(Overlay::ModelPicker {
            agent_id: agent_id.clone(),
            query: String::new(),
            models: Vec::new(),
            loading: true,
            selected: 0,
        });
        self.spawn_model_fetch(agent_id);
    }

    fn spawn_model_fetch(&self, agent_id: String) {
        let binary = self
            .registry
            .get(&agent_id)
            .map(|a| a.info().binary_path.clone())
            .unwrap_or_else(|| PathBuf::from(&agent_id));
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let models = fetch_models_for_agent(&agent_id, &binary).await;
            let _ = tx.send(BgMessage::ModelsLoaded { agent_id, models });
        });
    }
}

pub fn filter_models<'a>(models: &'a [ModelOption], query: &str) -> Vec<&'a ModelOption> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return models.iter().collect();
    }
    models
        .iter()
        .filter(|m| {
            m.id.to_ascii_lowercase().contains(&q)
                || m.display_name.to_ascii_lowercase().contains(&q)
                || m.label.to_ascii_lowercase().contains(&q)
        })
        .collect()
}

fn filter_palette(query: &str) -> Vec<(String, String)> {
    let q = query.to_ascii_lowercase();
    SLASH_COMMANDS
        .iter()
        .filter(|(c, d)| {
            q.is_empty()
                || c.to_ascii_lowercase().contains(&q)
                || d.to_ascii_lowercase().contains(&q)
        })
        .map(|(c, d)| (c.to_string(), d.to_string()))
        .collect()
}

fn prev_char_boundary(s: &str, idx: usize) -> usize {
    s[..idx]
        .char_indices()
        .next_back()
        .map(|(i, _)| i)
        .unwrap_or(0)
}

fn next_char_boundary(s: &str, idx: usize) -> usize {
    s[idx..]
        .char_indices()
        .nth(1)
        .map(|(i, _)| idx + i)
        .unwrap_or(s.len())
}
