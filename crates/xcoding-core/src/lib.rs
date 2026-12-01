//! XCoding's core request dispatcher and chat session lifecycle.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::Utc;

use serde_json::Value;
use thiserror::Error;
use xcoding_protocol::{
    CancelSessionParams, CancelSessionResult, ChatParams, ChatResult, ContextCompaction,
    ContextWindow, CreateSessionParams, CreateSessionResult, FileChangeKind, FileChangeSummary,
    FollowUpQueueEntry, FollowUpQueueStatus, GetConfigParams, GetConfigResult,
    GetSessionDetailParams, GetSessionDetailResult, JsonRpcRequest, JsonRpcResponse,
    ListSessionsParams, ListSessionsResult, LocalMemory, Message, MessageRole, ModelCallReport,
    PendingAction, PendingActionStatus, PersistedSessionEvent, PingResult, QueueFollowUpParams,
    ReplaySessionParams, ReplaySessionResult, ReplayStep, RestorePoint, RpcError, Session,
    SessionDetail, SessionDisplayDetail, SessionEvent, SessionMessagePage, SessionStatus,
    SetConfigParams, SetConfigResult, TaskSummary, ToolCall, ToolName, WorkspaceConfig,
};
pub use xcoding_store::{RedactionReport, StoredVisionDescription};
use xcoding_store::{SessionStore, StoreError};

fn temporary_sibling(path: &Path) -> PathBuf {
    match path.file_name().and_then(|value| value.to_str()) {
        Some(file_name) => path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(format!(".{file_name}.xcoding.tmp")),
        None => path.with_extension("xcoding.tmp"),
    }
}

fn write_text_utf8(path: &Path, text: &str) -> Result<(), CoreError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            CoreError::InvalidInput(format!("failed to create {}: {error}", parent.display()))
        })?;
    }
    let temporary = temporary_sibling(path);
    {
        let mut file = fs::File::create(&temporary).map_err(|error| {
            CoreError::InvalidInput(format!("failed to write {}: {error}", path.display()))
        })?;
        file.write_all(text.as_bytes()).map_err(|error| {
            CoreError::InvalidInput(format!("failed to write {}: {error}", path.display()))
        })?;
        file.sync_data().map_err(|error| {
            CoreError::InvalidInput(format!("failed to write {}: {error}", path.display()))
        })?;
    }
    #[cfg(windows)]
    {
        if path.exists() {
            fs::remove_file(path).map_err(|error| {
                CoreError::InvalidInput(format!("failed to write {}: {error}", path.display()))
            })?;
        }
    }
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(CoreError::InvalidInput(format!(
            "failed to write {}: {error}",
            path.display()
        )));
    }
    Ok(())
}

#[derive(Debug, Error)]
pub enum CoreError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("invalid chat input: {0}")]
    InvalidInput(String),
    #[error("session not found: {0}")]
    SessionNotFound(String),
}

/// Cross-thread cancel visibility for long-running tools and stream pollers.
#[derive(Clone, Default)]
pub struct CancelProbe {
    inner: Arc<Mutex<HashSet<uuid::Uuid>>>,
}

impl CancelProbe {
    pub fn mark(&self, session_id: uuid::Uuid) {
        self.inner
            .lock()
            .expect("cancel probe lock")
            .insert(session_id);
    }

    pub fn clear(&self, session_id: uuid::Uuid) {
        self.inner
            .lock()
            .expect("cancel probe lock")
            .remove(&session_id);
    }

    pub fn is_cancelled(&self, session_id: uuid::Uuid) -> bool {
        self.inner
            .lock()
            .expect("cancel probe lock")
            .contains(&session_id)
    }
}

pub struct CoreService {
    store: SessionStore,
    cancel_probe: CancelProbe,
}

impl CoreService {
    pub fn in_memory() -> Result<Self, CoreError> {
        Ok(Self {
            store: SessionStore::in_memory()?,
            cancel_probe: CancelProbe::default(),
        })
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self, CoreError> {
        Ok(Self {
            store: SessionStore::open(path)?,
            cancel_probe: CancelProbe::default(),
        })
    }

    pub fn cancel_probe(&self) -> CancelProbe {
        self.cancel_probe.clone()
    }

    pub fn backup_database(&self, path: impl AsRef<Path>) -> Result<(), CoreError> {
        self.store.backup_to(path).map_err(CoreError::from)
    }

    pub fn redact_historical_secrets(
        &self,
        redact: &dyn Fn(&str) -> String,
    ) -> Result<RedactionReport, CoreError> {
        self.store
            .redact_historical_secrets(redact)
            .map_err(CoreError::from)
    }

    pub fn ping(&self) -> PingResult {
        PingResult {
            ok: true,
            version: env!("CARGO_PKG_VERSION").to_owned(),
        }
    }

    pub fn start_chat(&self, params: ChatParams) -> Result<Session, CoreError> {
        if let Some(session_id) = params.session_id {
            return self.continue_chat(session_id, params);
        }
        if params.workspace_root.trim().is_empty() {
            return Err(CoreError::InvalidInput(
                "workspace_root must not be empty".to_owned(),
            ));
        }
        if params.message.trim().is_empty() {
            return Err(CoreError::InvalidInput(
                "message must not be empty".to_owned(),
            ));
        }

        let config = self.workspace_config(&params.workspace_root)?;
        let model = params
            .model
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| config.model.trim().to_owned());
        if model.is_empty() {
            return Err(CoreError::InvalidInput(
                "model must not be empty".to_owned(),
            ));
        }
        let derived_title = params
            .title
            .filter(|value| !value.trim().is_empty())
            .or_else(|| {
                let title = title_from_user_message(&params.message);
                if title.is_empty() { None } else { Some(title) }
            });
        let session = self.store.create_session(CreateSessionParams {
            workspace_root: params.workspace_root,
            mode: params.mode.unwrap_or(config.mode),
            provider: params.provider.unwrap_or(config.provider),
            model,
            title: derived_title,
        })?;
        let session = self.set_status(session.id, SessionStatus::Running)?;
        self.store
            .append_message(session.id, MessageRole::User, params.message)?;
        Ok(session)
    }

    /// Append a user follow-up to a finished session and mark it running again.
    pub fn continue_chat(
        &self,
        session_id: uuid::Uuid,
        params: ChatParams,
    ) -> Result<Session, CoreError> {
        if params.message.trim().is_empty() {
            return Err(CoreError::InvalidInput(
                "message must not be empty".to_owned(),
            ));
        }

        let session = self.session(session_id)?;
        if !params.workspace_root.trim().is_empty() {
            let requested = params.workspace_root.trim().replace('\\', "/");
            let existing = session.workspace_root.trim().replace('\\', "/");
            if !requested.eq_ignore_ascii_case(&existing) {
                return Err(CoreError::InvalidInput(
                    "session_id belongs to a different workspace_root".to_owned(),
                ));
            }
        }

        match session.status {
            // Cancelled is interruptible so Desktop can steer a run with a new message.
            SessionStatus::Done
            | SessionStatus::Failed
            | SessionStatus::Created
            | SessionStatus::Cancelled => {}
            SessionStatus::NeedUser => {
                return Err(CoreError::InvalidInput(
                    "session is waiting for approval; resolve or cancel it before continuing"
                        .to_owned(),
                ));
            }
            SessionStatus::Running => {
                return Err(CoreError::InvalidInput(
                    "session is already running".to_owned(),
                ));
            }
        }

        // Composer/CLI can switch model (and mode) between turns of the same session.
        if let Some(model) = params
            .model
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            if model != session.model {
                self.store
                    .set_session_model(session_id, model)
                    .map_err(CoreError::from)?
                    .ok_or_else(|| CoreError::InvalidInput("session not found".to_owned()))?;
            }
        }
        if let Some(mode) = params.mode {
            if mode != session.mode {
                self.store
                    .set_session_mode(session_id, mode)
                    .map_err(CoreError::from)?
                    .ok_or_else(|| CoreError::InvalidInput("session not found".to_owned()))?;
            }
        }

        self.cancel_probe.clear(session_id);
        self.store
            .append_message(session_id, MessageRole::User, params.message.trim())?;
        self.set_status(session_id, SessionStatus::Running)
    }
    pub fn workspace_config(&self, workspace_root: &str) -> Result<WorkspaceConfig, CoreError> {
        validate_workspace_root(workspace_root)?;
        let mut config = self
            .store
            .get_workspace_config(workspace_root)?
            .unwrap_or_else(|| WorkspaceConfig {
                workspace_root: workspace_root.to_owned(),
                mode: xcoding_protocol::Mode::Ask,
                provider: "openai".to_owned(),
                // No fallback model: callers must supply one until the workspace stores a choice.
                model: String::new(),
                command_allowlist: Vec::new(),
                command_denylist: Vec::new(),
                updated_at: Utc::now(),
            });
        config.command_allowlist = load_command_allowlist(workspace_root);
        config.command_denylist = load_command_denylist(workspace_root);
        Ok(config)
    }

    pub fn set_workspace_config(
        &self,
        params: SetConfigParams,
    ) -> Result<WorkspaceConfig, CoreError> {
        validate_workspace_root(&params.workspace_root)?;
        if params.provider != "openai" {
            return Err(CoreError::InvalidInput(
                "only the openai-compatible cloud provider is supported".to_owned(),
            ));
        }
        if params.model.trim().is_empty() {
            return Err(CoreError::InvalidInput(
                "model must not be empty".to_owned(),
            ));
        }
        let command_allowlist = if let Some(patterns) = params.command_allowlist {
            write_command_allowlist(&params.workspace_root, &patterns)?
        } else {
            load_command_allowlist(&params.workspace_root)
        };
        let command_denylist = if let Some(patterns) = params.command_denylist {
            write_command_denylist(&params.workspace_root, &patterns)?
        } else {
            load_command_denylist(&params.workspace_root)
        };
        let saved = self.store.set_workspace_config(WorkspaceConfig {
            workspace_root: params.workspace_root,
            mode: params.mode,
            provider: params.provider,
            model: params.model.trim().to_owned(),
            command_allowlist: Vec::new(),
            command_denylist: Vec::new(),
            updated_at: Utc::now(),
        })?;
        Ok(WorkspaceConfig {
            command_allowlist,
            command_denylist,
            ..saved
        })
    }

    pub fn task_summary(&self, session_id: uuid::Uuid) -> Result<TaskSummary, CoreError> {
        self.session(session_id)?;
        let mut latest_by_path = BTreeMap::<String, RestorePoint>::new();
        for restore_point in self.store.list_restore_points(session_id)? {
            latest_by_path.insert(restore_point.path.clone(), restore_point);
        }

        let mut file_changes = Vec::new();
        let mut lines_added = 0;
        let mut lines_removed = 0;
        for (path, restore_point) in latest_by_path {
            let original = restore_point.original_text.as_deref().unwrap_or("");
            let applied = restore_point.applied_text.as_deref().unwrap_or("");
            let kind = classify_file_change(restore_point.original_text.as_deref(), applied);
            let (added, removed) = line_change_counts(original, applied);
            lines_added += added;
            lines_removed += removed;
            file_changes.push(FileChangeSummary {
                path,
                kind,
                lines_added: added,
                lines_removed: removed,
            });
        }
        let changed_files = file_changes
            .iter()
            .map(|change| change.path.clone())
            .collect();

        let mut commands_run = 0;
        let mut commands_succeeded = 0;
        let mut commands_failed = 0;
        for event in self.store.list_events(session_id)? {
            if let SessionEvent::ToolEnd {
                tool_call, success, ..
            } = event.event
            {
                if tool_call.name == ToolName::RunCommand {
                    commands_run += 1;
                    if success {
                        commands_succeeded += 1;
                    } else {
                        commands_failed += 1;
                    }
                }
            }
        }
        Ok(TaskSummary {
            changed_files,
            file_changes,
            commands_run,
            commands_succeeded,
            commands_failed,
            lines_added,
            lines_removed,
            git_branch: None,
            git_status: None,
            git_diff: None,
        })
    }

    pub fn list_sessions(&self, workspace_root: Option<&str>) -> Result<Vec<Session>, CoreError> {
        self.store
            .list_sessions(workspace_root)
            .map_err(CoreError::from)
    }

    /// Create a new session containing the source conversation through the
    /// selected assistant message. The source session is never modified.
    pub fn branch_session(
        &self,
        source_session_id: uuid::Uuid,
        through_message_ids: Vec<uuid::Uuid>,
        title: Option<String>,
    ) -> Result<Session, CoreError> {
        if through_message_ids.is_empty() {
            return Err(CoreError::InvalidInput(
                "select at least one assistant message to branch".to_owned(),
            ));
        }
        let source = self
            .store
            .get_session(source_session_id)?
            .ok_or_else(|| CoreError::SessionNotFound(source_session_id.to_string()))?;
        let messages = self.store.list_messages(source_session_id)?;
        let mut seen_targets = HashSet::new();
        let mut target_indices = Vec::new();
        for message_id in through_message_ids {
            if !seen_targets.insert(message_id) {
                continue;
            }
            let index = messages
                .iter()
                .position(|message| message.id == message_id)
                .ok_or_else(|| CoreError::InvalidInput("branch message not found".to_owned()))?;
            if messages[index].role != MessageRole::Assistant {
                return Err(CoreError::InvalidInput(
                    "branch points must be assistant messages".to_owned(),
                ));
            }
            target_indices.push(index);
        }
        target_indices.sort_unstable();

        let mut copied_message_ids = HashSet::new();
        let mut selected_messages = Vec::new();
        for target_index in target_indices {
            let start = messages[..target_index]
                .iter()
                .rposition(|message| message.role == MessageRole::Assistant)
                .map(|index| index + 1)
                .unwrap_or(0);
            for message in &messages[start..=target_index] {
                if copied_message_ids.insert(message.id) {
                    selected_messages.push(message);
                }
            }
        }

        let branch_title = title
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .or_else(|| source.title.clone());
        let branch = self.store.create_session(CreateSessionParams {
            workspace_root: source.workspace_root.clone(),
            mode: source.mode.clone(),
            provider: source.provider.clone(),
            model: source.model.clone(),
            title: branch_title,
        })?;

        let copy_result = (|| -> Result<(), CoreError> {
            for message in selected_messages {
                let full = self
                    .store
                    .get_session_message(source_session_id, message.id)?
                    .ok_or_else(|| {
                        CoreError::InvalidInput("branch history message not found".to_owned())
                    })?;
                self.store.append_message_at(
                    branch.id,
                    full.role,
                    full.content,
                    full.created_at,
                )?;
            }
            Ok(())
        })();

        if let Err(error) = copy_result {
            let _ = self.store.delete_session(branch.id);
            return Err(error);
        }
        Ok(branch)
    }

    /// Flip any `Running` sessions left over from a previous process to `Cancelled`.
    /// Must be called once at process startup, before any chat turn can execute.
    pub fn reconcile_interrupted_sessions(&self) -> Result<usize, CoreError> {
        self.store
            .reconcile_interrupted_sessions()
            .map_err(CoreError::from)
    }

    pub fn purge_model_call_logs(&self, retention_days: u32) -> Result<usize, CoreError> {
        self.store
            .purge_model_call_logs(retention_days)
            .map_err(CoreError::from)
    }

    pub fn delete_session(&self, session_id: uuid::Uuid) -> Result<(), CoreError> {
        let deleted = self
            .store
            .delete_session(session_id)
            .map_err(CoreError::from)?;
        if !deleted {
            return Err(CoreError::SessionNotFound(session_id.to_string()));
        }
        self.cancel_probe.mark(session_id);
        Ok(())
    }

    pub fn delete_workspace_sessions(&self, workspace_root: &str) -> Result<usize, CoreError> {
        validate_workspace_root(workspace_root)?;
        self.store
            .delete_workspace_sessions(workspace_root)
            .map_err(CoreError::from)
    }

    pub fn rename_session(
        &self,
        session_id: uuid::Uuid,
        title: impl Into<String>,
    ) -> Result<Session, CoreError> {
        let title = title.into();
        let title = title.trim();
        if title.is_empty() {
            return Err(CoreError::InvalidInput(
                "session title must not be empty".to_owned(),
            ));
        }
        self.store
            .set_session_title(session_id, title)
            .map_err(CoreError::from)?
            .ok_or_else(|| CoreError::SessionNotFound(session_id.to_string()))
    }

    pub fn list_follow_up_queue(
        &self,
        session_id: uuid::Uuid,
    ) -> Result<Vec<FollowUpQueueEntry>, CoreError> {
        self.store
            .list_follow_up_queue(session_id)
            .map_err(CoreError::from)
    }

    pub fn queue_follow_up(
        &self,
        params: QueueFollowUpParams,
    ) -> Result<FollowUpQueueEntry, CoreError> {
        self.store.queue_follow_up(params).map_err(CoreError::from)
    }

    pub fn set_follow_up_queue_status(
        &self,
        session_id: uuid::Uuid,
        follow_up_id: uuid::Uuid,
        status: FollowUpQueueStatus,
    ) -> Result<Option<FollowUpQueueEntry>, CoreError> {
        self.store
            .set_follow_up_queue_status(session_id, follow_up_id, status)
            .map_err(CoreError::from)
    }

    pub fn mark_queued_follow_ups_not_started(
        &self,
        session_id: uuid::Uuid,
    ) -> Result<usize, CoreError> {
        self.store
            .mark_queued_follow_ups_not_started(session_id)
            .map_err(CoreError::from)
    }

    pub fn delete_follow_up_queue_entry(
        &self,
        session_id: uuid::Uuid,
        follow_up_id: uuid::Uuid,
    ) -> Result<bool, CoreError> {
        self.store
            .delete_follow_up_queue_entry(session_id, follow_up_id)
            .map_err(CoreError::from)
    }

    pub fn messages(&self, session_id: uuid::Uuid) -> Result<Vec<Message>, CoreError> {
        self.store
            .list_messages(session_id)
            .map_err(CoreError::from)
    }

    pub fn message_count(&self, session_id: uuid::Uuid) -> Result<usize, CoreError> {
        self.store
            .count_messages(session_id)
            .map_err(CoreError::from)
    }

    pub fn latest_context_window_start(&self, session_id: uuid::Uuid) -> Result<usize, CoreError> {
        self.store
            .latest_context_window_start(session_id)
            .map_err(CoreError::from)
    }

    pub fn create_context_window(
        &self,
        session_id: uuid::Uuid,
        start_message_count: usize,
    ) -> Result<usize, CoreError> {
        self.store
            .create_context_window(session_id, start_message_count)
            .map_err(CoreError::from)
    }

    pub fn context_windows(&self, session_id: uuid::Uuid) -> Result<Vec<ContextWindow>, CoreError> {
        self.store
            .list_context_windows(session_id)
            .map_err(CoreError::from)
    }

    pub fn history_page(
        &self,
        session_id: uuid::Uuid,
        offset: usize,
        limit: usize,
    ) -> Result<Vec<Message>, CoreError> {
        self.store
            .list_messages_page(session_id, offset, limit)
            .map_err(CoreError::from)
    }

    pub fn history_message(
        &self,
        session_id: uuid::Uuid,
        message_id: uuid::Uuid,
    ) -> Result<Option<Message>, CoreError> {
        self.store
            .get_session_message(session_id, message_id)
            .map_err(CoreError::from)
    }

    pub fn search_history(
        &self,
        session_id: uuid::Uuid,
        query: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Vec<Message>, CoreError> {
        self.store
            .search_session_messages(session_id, query, offset, limit)
            .map_err(CoreError::from)
    }
    pub fn context_compaction(
        &self,
        session_id: uuid::Uuid,
    ) -> Result<Option<ContextCompaction>, CoreError> {
        self.store
            .get_context_compaction(session_id)
            .map_err(CoreError::from)
    }

    pub fn save_context_compaction(
        &self,
        session_id: uuid::Uuid,
        summary: impl Into<String>,
        compacted_message_count: usize,
    ) -> Result<ContextCompaction, CoreError> {
        self.store
            .save_context_compaction(ContextCompaction {
                session_id,
                summary: summary.into(),
                compacted_message_count,
                updated_at: Utc::now(),
            })
            .map_err(CoreError::from)
    }

    pub fn save_local_memory(
        &self,
        workspace_root: &str,
        content: &str,
    ) -> Result<Option<LocalMemory>, CoreError> {
        self.store
            .save_local_memory(workspace_root, content)
            .map_err(CoreError::from)
    }

    pub fn local_memories(
        &self,
        workspace_root: &str,
        limit: usize,
    ) -> Result<Vec<LocalMemory>, CoreError> {
        self.store
            .list_local_memories(workspace_root, limit)
            .map_err(CoreError::from)
    }

    pub fn local_memories_page(
        &self,
        workspace_root: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Vec<LocalMemory>, CoreError> {
        self.store
            .list_local_memories_page(workspace_root, offset, limit)
            .map_err(CoreError::from)
    }

    pub fn local_memory(
        &self,
        workspace_root: &str,
        memory_id: uuid::Uuid,
    ) -> Result<Option<LocalMemory>, CoreError> {
        self.store
            .get_local_memory(workspace_root, memory_id)
            .map_err(CoreError::from)
    }

    pub fn search_local_memories(
        &self,
        workspace_root: &str,
        query: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Vec<LocalMemory>, CoreError> {
        self.store
            .search_local_memories(workspace_root, query, offset, limit)
            .map_err(CoreError::from)
    }

    pub fn replace_local_memory(
        &self,
        workspace_root: &str,
        memory_id: uuid::Uuid,
        content: &str,
    ) -> Result<Option<LocalMemory>, CoreError> {
        self.store
            .replace_local_memory(workspace_root, memory_id, content)
            .map_err(CoreError::from)
    }

    pub fn count_local_memories(&self, workspace_root: &str) -> Result<usize, CoreError> {
        self.store
            .count_local_memories(workspace_root)
            .map_err(CoreError::from)
    }

    pub fn clear_local_memories(&self, workspace_root: &str) -> Result<usize, CoreError> {
        self.store
            .clear_local_memories(workspace_root)
            .map_err(CoreError::from)
    }

    pub fn vision_description(
        &self,
        cache_key: &str,
    ) -> Result<Option<StoredVisionDescription>, CoreError> {
        self.store
            .get_vision_description(cache_key)
            .map_err(CoreError::from)
    }

    pub fn save_vision_description(
        &self,
        cache_key: &str,
        delegate_model: &str,
        session_id: Option<uuid::Uuid>,
        description: &str,
    ) -> Result<(), CoreError> {
        self.store
            .save_vision_description(cache_key, delegate_model, session_id, description)
            .map_err(CoreError::from)
    }

    pub fn get_vision_route_status(&self, route_key: &str) -> Result<Option<String>, CoreError> {
        self.store
            .get_vision_route_status(route_key)
            .map_err(CoreError::from)
    }

    pub fn save_vision_route_status(&self, route_key: &str, status: &str) -> Result<(), CoreError> {
        self.store
            .save_vision_route_status(route_key, status)
            .map_err(CoreError::from)
    }

    pub fn session(&self, session_id: uuid::Uuid) -> Result<Session, CoreError> {
        self.store
            .get_session(session_id)?
            .ok_or_else(|| CoreError::SessionNotFound(session_id.to_string()))
    }

    pub fn session_detail(&self, session_id: uuid::Uuid) -> Result<SessionDetail, CoreError> {
        Ok(SessionDetail {
            session: self.session(session_id)?,
            messages: self.store.list_messages(session_id)?,
            pending_actions: self.store.list_pending_actions(session_id)?,
            restore_points: self.store.list_restore_points(session_id)?,
            events: self.store.list_events(session_id)?,
        })
    }

    pub fn session_display_detail(
        &self,
        session_id: uuid::Uuid,
        page_offset: Option<usize>,
        page_size: usize,
    ) -> Result<SessionDisplayDetail, CoreError> {
        let session = self.session(session_id)?;
        let total_messages = self.store.count_messages(session_id)?;
        let offset = page_offset.unwrap_or_else(|| total_messages.saturating_sub(page_size));
        let page = self
            .store
            .list_message_previews_page(session_id, offset, page_size)?;
        Ok(SessionDisplayDetail {
            session,
            page,
            pending_actions: self.store.list_pending_actions(session_id)?,
            restore_points: self.store.list_restore_points(session_id)?,
            events: self.store.list_events(session_id)?,
            follow_up_queue: self.store.list_follow_up_queue(session_id)?,
        })
    }

    pub fn session_message_page(
        &self,
        session_id: uuid::Uuid,
        offset: usize,
        limit: usize,
    ) -> Result<SessionMessagePage, CoreError> {
        self.store
            .list_message_previews_page(session_id, offset, limit)
            .map_err(CoreError::from)
    }

    pub fn session_events(
        &self,
        session_id: uuid::Uuid,
    ) -> Result<Vec<PersistedSessionEvent>, CoreError> {
        self.store.list_events(session_id).map_err(CoreError::from)
    }

    pub fn open_tool_output_attachment(
        &self,
        session_id: uuid::Uuid,
        message_id: uuid::Uuid,
    ) -> Result<PathBuf, CoreError> {
        self.store
            .open_tool_output_attachment(session_id, message_id)
            .map_err(CoreError::from)
    }

    pub fn session_replay(&self, session_id: uuid::Uuid) -> Result<ReplaySessionResult, CoreError> {
        let session = self.session(session_id)?;
        let events = self.store.list_events(session_id)?;
        Ok(ReplaySessionResult {
            session,
            steps: build_replay_steps(&events),
            events,
        })
    }

    pub fn model_call_report(
        &self,
        timezone_offset_minutes: i32,
    ) -> Result<ModelCallReport, CoreError> {
        Ok(self.store.model_call_report(timezone_offset_minutes)?)
    }

    pub fn restore_point(
        &self,
        session_id: uuid::Uuid,
        restore_point_id: uuid::Uuid,
    ) -> Result<RestorePoint, CoreError> {
        let restore_point = self
            .store
            .get_restore_point(restore_point_id)?
            .ok_or_else(|| {
                CoreError::InvalidInput(format!("restore point not found: {restore_point_id}"))
            })?;
        if restore_point.session_id != session_id {
            return Err(CoreError::InvalidInput(
                "restore point does not belong to this session".to_owned(),
            ));
        }
        Ok(restore_point)
    }

    pub fn record_event(&self, event: &SessionEvent) -> Result<PersistedSessionEvent, CoreError> {
        Ok(self.store.record_event(event)?)
    }

    pub fn is_session_cancelled(&self, session_id: uuid::Uuid) -> Result<bool, CoreError> {
        if self.cancel_probe.is_cancelled(session_id) {
            return Ok(true);
        }
        Ok(self.session(session_id)?.status == SessionStatus::Cancelled)
    }

    pub fn cancel_session(
        &self,
        session_id: uuid::Uuid,
        partial_assistant: Option<&str>,
    ) -> Result<Session, CoreError> {
        let session = self.session(session_id)?;
        if !matches!(
            session.status,
            SessionStatus::Running | SessionStatus::NeedUser
        ) {
            return Err(CoreError::InvalidInput(
                "only active sessions can be cancelled".to_owned(),
            ));
        }
        if let Some(content) = partial_assistant
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let messages = self.messages(session_id)?;
            let already = messages
                .last()
                .map(|message| message.role == MessageRole::Assistant && message.content == content)
                .unwrap_or(false);
            if !already {
                let _ = self.record_assistant_message(session_id, content);
            }
        }
        self.store.reject_pending_actions(session_id)?;
        self.cancel_probe.mark(session_id);
        self.set_status(session_id, SessionStatus::Cancelled)
    }

    pub fn create_pending_action(
        &self,
        session_id: uuid::Uuid,
        tool_call: ToolCall,
    ) -> Result<PendingAction, CoreError> {
        self.store
            .create_pending_action(session_id, tool_call)
            .map_err(CoreError::from)
    }

    pub fn resolve_pending_action(
        &self,
        session_id: uuid::Uuid,
        action_id: uuid::Uuid,
        approved: bool,
    ) -> Result<PendingAction, CoreError> {
        let session = self.session(session_id)?;
        if session.status != SessionStatus::NeedUser {
            return Err(CoreError::InvalidInput(
                "actions can only be resolved while a session is waiting for approval".to_owned(),
            ));
        }
        let action = self.store.get_pending_action(action_id)?.ok_or_else(|| {
            CoreError::InvalidInput(format!("pending action not found: {action_id}"))
        })?;
        if action.session_id != session_id {
            return Err(CoreError::InvalidInput(
                "pending action does not belong to this session".to_owned(),
            ));
        }
        let status = if approved {
            PendingActionStatus::Approved
        } else {
            PendingActionStatus::Rejected
        };
        self.store
            .resolve_pending_action(action_id, status)?
            .ok_or_else(|| {
                CoreError::InvalidInput("pending action has already been resolved".to_owned())
            })
    }

    pub fn pause_chat(&self, session_id: uuid::Uuid) -> Result<Session, CoreError> {
        self.set_status(session_id, SessionStatus::NeedUser)
    }

    pub fn resume_chat(&self, session_id: uuid::Uuid) -> Result<Session, CoreError> {
        let session = self.session(session_id)?;
        if session.status == SessionStatus::Cancelled {
            return Err(CoreError::InvalidInput(
                "cancelled sessions cannot be resumed".to_owned(),
            ));
        }
        self.set_status(session_id, SessionStatus::Running)
    }

    pub fn create_restore_point(
        &self,
        session_id: uuid::Uuid,
        path: &str,
        original_text: Option<&str>,
        applied_text: &str,
    ) -> Result<RestorePoint, CoreError> {
        self.store
            .create_restore_point(session_id, path, original_text, applied_text)
            .map_err(CoreError::from)
    }

    pub fn record_tool_message(
        &self,
        session_id: uuid::Uuid,
        content: impl Into<String>,
    ) -> Result<Message, CoreError> {
        Ok(self
            .store
            .append_message(session_id, MessageRole::Tool, content)?)
    }
    pub fn record_assistant_message(
        &self,
        session_id: uuid::Uuid,
        content: impl Into<String>,
    ) -> Result<Message, CoreError> {
        Ok(self
            .store
            .append_message(session_id, MessageRole::Assistant, content)?)
    }

    pub fn complete_chat(
        &self,
        session_id: uuid::Uuid,
        content: impl Into<String>,
    ) -> Result<ChatResult, CoreError> {
        let session = self.session(session_id)?;
        if session.status == SessionStatus::Cancelled {
            return Ok(ChatResult {
                session,
                message: None,
            });
        }
        let message = self
            .store
            .append_message(session_id, MessageRole::Assistant, content)?;
        let session = self.set_status(session_id, SessionStatus::Done)?;
        Ok(ChatResult {
            session,
            message: Some(message),
        })
    }

    pub fn fail_chat(&self, session_id: uuid::Uuid) -> Result<Session, CoreError> {
        let session = self.session(session_id)?;
        if matches!(
            session.status,
            SessionStatus::Cancelled | SessionStatus::Done
        ) {
            return Ok(session);
        }
        self.set_status(session_id, SessionStatus::Failed)
    }

    pub fn dispatch(&self, request: JsonRpcRequest) -> JsonRpcResponse {
        let id = request.id.clone();

        if !request.is_valid_version() {
            return JsonRpcResponse::failure(
                id,
                RpcError::invalid_request("jsonrpc must be exactly \"2.0\""),
            );
        }

        let result = match request.method.as_str() {
            "system.ping" => Ok(serde_json::to_value(self.ping()).expect("ping serializes")),
            "session.create" => self.create_session(request.params),
            "session.list" => self.list_sessions_rpc(request.params),
            "session.detail" => self.session_detail_rpc(request.params),
            "session.replay" => self.session_replay_rpc(request.params),
            "session.cancel" => self.cancel_session_rpc(request.params),
            "config.get" => self.config_get_rpc(request.params),
            "config.set" => self.config_set_rpc(request.params),
            _ => return JsonRpcResponse::failure(id, RpcError::method_not_found(request.method)),
        };

        match result {
            Ok(result) => JsonRpcResponse::success(id, result),
            Err(error) => JsonRpcResponse::failure(id, error),
        }
    }

    fn set_status(
        &self,
        session_id: uuid::Uuid,
        status: SessionStatus,
    ) -> Result<Session, CoreError> {
        self.store
            .set_session_status(session_id, status)?
            .ok_or_else(|| CoreError::SessionNotFound(session_id.to_string()))
    }

    fn create_session(&self, params: Value) -> Result<Value, RpcError> {
        let mut params: CreateSessionParams = serde_json::from_value(params).map_err(|error| {
            RpcError::invalid_params(format!("invalid session.create params: {error}"))
        })?;
        // No global fallback model: inherit the workspace choice, otherwise reject the call.
        if params.model.trim().is_empty() {
            let config =
                self.workspace_config(&params.workspace_root)
                    .map_err(|error| match error {
                        CoreError::InvalidInput(message) => RpcError::invalid_params(message),
                        other => RpcError::internal(other.to_string()),
                    })?;
            params.model = config.model;
        }
        let session = self
            .store
            .create_session(params)
            .map_err(|error| match error {
                StoreError::InvalidInput(message) => RpcError::invalid_params(message),
                other => RpcError::internal(other.to_string()),
            })?;
        serde_json::to_value(CreateSessionResult { session })
            .map_err(|error| RpcError::internal(error.to_string()))
    }

    fn list_sessions_rpc(&self, params: Value) -> Result<Value, RpcError> {
        let params: ListSessionsParams = serde_json::from_value(params).map_err(|error| {
            RpcError::invalid_params(format!("invalid session.list params: {error}"))
        })?;
        let sessions = self
            .store
            .list_sessions(params.workspace_root.as_deref())
            .map_err(|error| RpcError::internal(error.to_string()))?;
        serde_json::to_value(ListSessionsResult { sessions })
            .map_err(|error| RpcError::internal(error.to_string()))
    }

    fn session_detail_rpc(&self, params: Value) -> Result<Value, RpcError> {
        let params: GetSessionDetailParams = serde_json::from_value(params).map_err(|error| {
            RpcError::invalid_params(format!("invalid session.detail params: {error}"))
        })?;
        let detail = self
            .session_detail(params.session_id)
            .map_err(|error| RpcError::internal(error.to_string()))?;
        serde_json::to_value(GetSessionDetailResult { detail })
            .map_err(|error| RpcError::internal(error.to_string()))
    }

    fn session_replay_rpc(&self, params: Value) -> Result<Value, RpcError> {
        let params: ReplaySessionParams = serde_json::from_value(params).map_err(|error| {
            RpcError::invalid_params(format!("invalid session.replay params: {error}"))
        })?;
        let replay = self
            .session_replay(params.session_id)
            .map_err(|error| RpcError::internal(error.to_string()))?;
        serde_json::to_value(replay).map_err(|error| RpcError::internal(error.to_string()))
    }

    fn config_get_rpc(&self, params: Value) -> Result<Value, RpcError> {
        let params: GetConfigParams = serde_json::from_value(params).map_err(|error| {
            RpcError::invalid_params(format!("invalid config.get params: {error}"))
        })?;
        let config =
            self.workspace_config(&params.workspace_root)
                .map_err(|error| match error {
                    CoreError::InvalidInput(message) => RpcError::invalid_params(message),
                    other => RpcError::internal(other.to_string()),
                })?;
        serde_json::to_value(GetConfigResult { config })
            .map_err(|error| RpcError::internal(error.to_string()))
    }

    fn config_set_rpc(&self, params: Value) -> Result<Value, RpcError> {
        let params: SetConfigParams = serde_json::from_value(params).map_err(|error| {
            RpcError::invalid_params(format!("invalid config.set params: {error}"))
        })?;
        let config = self
            .set_workspace_config(params)
            .map_err(|error| match error {
                CoreError::InvalidInput(message) => RpcError::invalid_params(message),
                other => RpcError::internal(other.to_string()),
            })?;
        serde_json::to_value(SetConfigResult { config })
            .map_err(|error| RpcError::internal(error.to_string()))
    }

    fn cancel_session_rpc(&self, params: Value) -> Result<Value, RpcError> {
        let params: CancelSessionParams = serde_json::from_value(params).map_err(|error| {
            RpcError::invalid_params(format!("invalid session.cancel params: {error}"))
        })?;
        let session = self
            .cancel_session(params.session_id, params.partial_assistant.as_deref())
            .map_err(|error| match error {
                CoreError::InvalidInput(message) => RpcError::invalid_params(message),
                other => RpcError::internal(other.to_string()),
            })?;
        serde_json::to_value(CancelSessionResult { session })
            .map_err(|error| RpcError::internal(error.to_string()))
    }
}

fn build_replay_steps(events: &[PersistedSessionEvent]) -> Vec<ReplayStep> {
    let mut steps = Vec::new();
    for item in events {
        match &item.event {
            SessionEvent::Plan {
                steps: plan_steps, ..
            } => {
                for plan in plan_steps {
                    steps.push(ReplayStep {
                        kind: "plan".to_owned(),
                        summary: plan.description.clone(),
                        tool_name: None,
                        success: None,
                    });
                }
            }
            SessionEvent::ToolStart {
                tool_call, summary, ..
            } => {
                steps.push(ReplayStep {
                    kind: "tool_start".to_owned(),
                    summary: summary.clone(),
                    tool_name: Some(tool_call.name.clone()),
                    success: None,
                });
            }
            SessionEvent::ToolEnd {
                tool_call,
                success,
                summary,
                ..
            } => {
                steps.push(ReplayStep {
                    kind: "tool_end".to_owned(),
                    summary: summary.clone(),
                    tool_name: Some(tool_call.name.clone()),
                    success: Some(*success),
                });
            }
            SessionEvent::ApprovalRequested { summary, .. } => {
                steps.push(ReplayStep {
                    kind: "approval_requested".to_owned(),
                    summary: summary.clone(),
                    tool_name: None,
                    success: None,
                });
            }
            SessionEvent::PatchPreview { preview, .. } => {
                steps.push(ReplayStep {
                    kind: "patch_preview".to_owned(),
                    summary: format!("Preview {}", preview.path),
                    tool_name: Some(ToolName::ApplyPatch),
                    success: None,
                });
            }
            SessionEvent::RestorePointRolledBack { summary, .. } => {
                steps.push(ReplayStep {
                    kind: "restore_point_rolled_back".to_owned(),
                    summary: summary.clone(),
                    tool_name: None,
                    success: Some(true),
                });
            }
            SessionEvent::SessionCancelled { message, .. } => {
                steps.push(ReplayStep {
                    kind: "session_cancelled".to_owned(),
                    summary: message.clone(),
                    tool_name: None,
                    success: Some(false),
                });
            }
            SessionEvent::TaskCompleted { summary, .. } => {
                steps.push(ReplayStep {
                    kind: "task_completed".to_owned(),
                    summary: format!(
                        "changed={} commands={}/{}/{}",
                        summary.changed_files.len(),
                        summary.commands_run,
                        summary.commands_succeeded,
                        summary.commands_failed
                    ),
                    tool_name: None,
                    success: Some(true),
                });
            }
            SessionEvent::MessageCompleted { message, .. } => {
                if message.role == MessageRole::Assistant {
                    steps.push(ReplayStep {
                        kind: "assistant_message".to_owned(),
                        summary: message.content.clone(),
                        tool_name: None,
                        success: Some(true),
                    });
                }
            }
            SessionEvent::Retrying { .. }
            | SessionEvent::StreamReset { .. }
            | SessionEvent::ModelCall { .. }
            | SessionEvent::MemoryCitations { .. }
            | SessionEvent::ToolOutput { .. }
            | SessionEvent::ContextCompacted { .. } => {}
            SessionEvent::Error { message, .. } => {
                steps.push(ReplayStep {
                    kind: "error".to_owned(),
                    summary: message.clone(),
                    tool_name: None,
                    success: Some(false),
                });
            }
            SessionEvent::VisionDelegateStart {
                image_count,
                delegate_model,
                historical,
                ..
            } => {
                steps.push(ReplayStep {
                    kind: "vision_delegate_start".to_owned(),
                    summary: if *historical {
                        format!(
                            "使用 {} 分析历史消息中的 {} 张图片",
                            delegate_model, image_count
                        )
                    } else {
                        format!("使用 {} 分析 {} 张图片", delegate_model, image_count)
                    },
                    tool_name: None,
                    success: None,
                });
            }
            SessionEvent::VisionDelegateSuccess {
                image_count,
                description_length,
                ..
            } => {
                steps.push(ReplayStep {
                    kind: "vision_delegate_success".to_owned(),
                    summary: format!(
                        "✓ 已生成图片描述（{} 张，{} 字符）",
                        image_count, description_length
                    ),
                    tool_name: None,
                    success: Some(true),
                });
            }
            SessionEvent::VisionDelegateFailed {
                image_count, error, ..
            } => {
                steps.push(ReplayStep {
                    kind: "vision_delegate_failed".to_owned(),
                    summary: format!("✗ 视觉分析失败（{} 张图片）: {}", image_count, error),
                    tool_name: None,
                    success: Some(false),
                });
            }
            SessionEvent::VisionDescriptionsApplied {
                image_count,
                historical_chars,
                truncated,
                ..
            } => {
                steps.push(ReplayStep {
                    kind: "vision_descriptions_applied".to_owned(),
                    summary: if *truncated {
                        format!(
                            "已注入 {} 张图片的描述（历史 {} 字符，已达上限并裁剪）",
                            image_count, historical_chars
                        )
                    } else {
                        format!(
                            "已注入 {} 张图片的描述（历史 {} 字符）",
                            image_count, historical_chars
                        )
                    },
                    tool_name: None,
                    success: Some(true),
                });
            }
            SessionEvent::TextDelta { .. } => {}
        }
    }
    steps
}

fn load_command_allowlist(workspace_root: &str) -> Vec<String> {
    let path = Path::new(workspace_root).join(xcoding_policy::COMMAND_ALLOWLIST_RELATIVE_PATH);
    match std::fs::read_to_string(path) {
        Ok(text) => xcoding_policy::parse_command_allowlist(&text),
        Err(_) => Vec::new(),
    }
}

fn write_command_allowlist(
    workspace_root: &str,
    patterns: &[String],
) -> Result<Vec<String>, CoreError> {
    let mut normalized = Vec::new();
    for pattern in patterns {
        let value = xcoding_policy::normalize_allowlist_pattern(pattern)
            .map_err(CoreError::InvalidInput)?;
        if !normalized.iter().any(|existing| existing == &value) {
            normalized.push(value);
        }
    }
    let path = Path::new(workspace_root).join(xcoding_policy::COMMAND_ALLOWLIST_RELATIVE_PATH);
    write_text_utf8(
        &path,
        &xcoding_policy::render_command_allowlist_file(&normalized),
    )?;
    Ok(normalized)
}

fn load_command_denylist(workspace_root: &str) -> Vec<String> {
    let path = Path::new(workspace_root).join(xcoding_policy::COMMAND_DENYLIST_RELATIVE_PATH);
    match std::fs::read_to_string(path) {
        Ok(text) => xcoding_policy::parse_command_denylist(&text),
        Err(_) => Vec::new(),
    }
}

fn write_command_denylist(
    workspace_root: &str,
    patterns: &[String],
) -> Result<Vec<String>, CoreError> {
    let mut normalized = Vec::new();
    for pattern in patterns {
        let value =
            xcoding_policy::normalize_denylist_pattern(pattern).map_err(CoreError::InvalidInput)?;
        if !normalized.iter().any(|existing| existing == &value) {
            normalized.push(value);
        }
    }
    let path = Path::new(workspace_root).join(xcoding_policy::COMMAND_DENYLIST_RELATIVE_PATH);
    write_text_utf8(
        &path,
        &xcoding_policy::render_command_denylist_file(&normalized),
    )?;
    Ok(normalized)
}

fn validate_workspace_root(workspace_root: &str) -> Result<(), CoreError> {
    if workspace_root.trim().is_empty() {
        return Err(CoreError::InvalidInput(
            "workspace_root must not be empty".to_owned(),
        ));
    }
    Ok(())
}

fn classify_file_change(original: Option<&str>, applied: &str) -> FileChangeKind {
    match original {
        None => {
            if applied.is_empty() {
                FileChangeKind::Modified
            } else {
                FileChangeKind::Created
            }
        }
        Some(original) if original.is_empty() && !applied.is_empty() => FileChangeKind::Created,
        Some(original) if !original.is_empty() && applied.is_empty() => FileChangeKind::Deleted,
        Some(_) => FileChangeKind::Modified,
    }
}

fn line_change_counts(original: &str, applied: &str) -> (u32, u32) {
    let mut counts = HashMap::<&str, i32>::new();
    if !original.is_empty() {
        for line in original.lines() {
            *counts.entry(line).or_default() -= 1;
        }
    }
    if !applied.is_empty() {
        for line in applied.lines() {
            *counts.entry(line).or_default() += 1;
        }
    }

    let mut added = 0u32;
    let mut removed = 0u32;
    for delta in counts.values() {
        if *delta > 0 {
            added += *delta as u32;
        } else if *delta < 0 {
            removed += (-*delta) as u32;
        }
    }
    (added, removed)
}

fn title_from_user_message(message: &str) -> String {
    let cleaned = message
        .lines()
        .filter(|line| !line.contains("xcoding-images"))
        .collect::<Vec<_>>()
        .join("\n");
    let source = if cleaned.trim().is_empty() {
        "Image"
    } else {
        cleaned.as_str()
    };
    let line = source
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let collapsed = line.split_whitespace().collect::<Vec<_>>().join(" ");
    const MAX_CHARS: usize = 48;
    if collapsed.chars().count() <= MAX_CHARS {
        return collapsed;
    }
    let mut out: String = collapsed
        .chars()
        .take(MAX_CHARS.saturating_sub(1))
        .collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use xcoding_protocol::{
        JsonRpcRequest, JsonRpcResponse, Mode, PlanStep, PlanStepStatus, SessionEvent, ToolCall,
        ToolName,
    };

    use super::*;

    #[test]
    fn serves_ping() {
        let core = CoreService::in_memory().expect("core starts");
        let response = core.dispatch(JsonRpcRequest::new(json!(1), "system.ping", json!({})));

        match response {
            JsonRpcResponse::Success { result, .. } => assert_eq!(result["ok"], true),
            JsonRpcResponse::Failure { error, .. } => panic!("unexpected error: {error:?}"),
        }
    }

    #[test]
    fn renames_session_and_persists_title() {
        let core = CoreService::in_memory().expect("core starts");
        let session = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/demo".to_owned(),
                message: "Original task".to_owned(),
                mode: None,
                provider: None,
                model: Some("test-model".to_owned()),
                title: None,
                session_id: None,
                images: None,
            })
            .expect("chat starts");

        let renamed = core
            .rename_session(session.id, "  Renamed task  ")
            .expect("session renames");

        assert_eq!(renamed.title.as_deref(), Some("Renamed task"));
        assert_eq!(
            core.session(session.id)
                .expect("session loads")
                .title
                .as_deref(),
            Some("Renamed task")
        );
        assert!(matches!(
            core.rename_session(session.id, "   "),
            Err(CoreError::InvalidInput(_))
        ));
    }

    #[test]
    fn creates_and_lists_sessions() {
        let core = CoreService::in_memory().expect("core starts");
        let create = core.dispatch(JsonRpcRequest::new(
            json!(1),
            "session.create",
            json!({ "workspace_root": "D:/work/demo", "title": "Demo", "model": "test-model" }),
        ));
        assert!(matches!(create, JsonRpcResponse::Success { .. }));

        let list = core.dispatch(JsonRpcRequest::new(
            json!(2),
            "session.list",
            json!({ "workspace_root": "D:/work/demo" }),
        ));
        match list {
            JsonRpcResponse::Success { result, .. } => {
                assert_eq!(result["sessions"].as_array().expect("array").len(), 1)
            }
            JsonRpcResponse::Failure { error, .. } => panic!("unexpected error: {error:?}"),
        }
    }

    #[test]
    fn rejects_sessions_and_chats_without_a_model() {
        let core = CoreService::in_memory().expect("core starts");
        let created = core.dispatch(JsonRpcRequest::new(
            json!(1),
            "session.create",
            json!({ "workspace_root": "D:/work/demo", "title": "Demo" }),
        ));
        match created {
            JsonRpcResponse::Failure { error, .. } => {
                assert!(
                    error.message.contains("model must not be empty"),
                    "unexpected error: {error:?}"
                );
            }
            JsonRpcResponse::Success { .. } => panic!("session.create must require a model"),
        }

        let chat = core.start_chat(ChatParams {
            workspace_root: "D:/work/demo".to_owned(),
            message: "Explain this project".to_owned(),
            mode: None,
            provider: None,
            model: None,
            title: None,
            session_id: None,
            images: None,
        });
        assert!(matches!(chat, Err(CoreError::InvalidInput(_))));
    }

    #[test]
    fn persists_workspace_defaults_and_uses_them_for_chats() {
        let core = CoreService::in_memory().expect("core starts");
        let workspace_root = "D:/work/configured";
        let defaults = core
            .workspace_config(workspace_root)
            .expect("defaults load");
        assert_eq!(defaults.mode, Mode::Ask);
        assert_eq!(defaults.provider, "openai");
        assert!(
            defaults.model.is_empty(),
            "unconfigured workspaces must not synthesize a fallback model"
        );

        let saved = core
            .set_workspace_config(SetConfigParams {
                workspace_root: workspace_root.to_owned(),
                mode: Mode::AutoEdit,
                provider: "openai".to_owned(),
                model: "configured-model".to_owned(),
                command_allowlist: None,
                command_denylist: None,
            })
            .expect("config saves");
        assert_eq!(saved.mode, Mode::AutoEdit);
        assert_eq!(saved.model, "configured-model");
        assert!(saved.command_allowlist.is_empty());

        let session = core
            .start_chat(ChatParams {
                workspace_root: workspace_root.to_owned(),
                message: "Use workspace defaults".to_owned(),
                mode: None,
                provider: None,
                model: None,
                title: None,

                session_id: None,
                images: None,
            })
            .expect("chat starts");
        assert_eq!(session.mode, Mode::AutoEdit);
        assert_eq!(session.provider, "openai");
        assert_eq!(session.model, "configured-model");
    }

    #[test]
    fn summarizes_changed_files_and_command_results() {
        let core = CoreService::in_memory().expect("core starts");
        let session = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/summary".to_owned(),
                message: "Summarize work".to_owned(),
                mode: None,
                provider: None,
                model: Some("test-model".to_owned()),
                title: None,

                session_id: None,
                images: None,
            })
            .expect("chat starts");
        core.create_restore_point(session.id, "src/a.rs", Some("old"), "new")
            .expect("first restore point saves");
        core.create_restore_point(session.id, "src/a.rs", Some("new"), "newer")
            .expect("second restore point saves");
        core.create_restore_point(session.id, "src/b.rs", None, "created")
            .expect("third restore point saves");
        for (id, success) in [("command_ok", true), ("command_failed", false)] {
            core.record_event(&SessionEvent::ToolEnd {
                session_id: session.id,
                tool_call: ToolCall {
                    id: id.to_owned(),
                    name: ToolName::RunCommand,
                    arguments: json!({ "command": "echo test" }),
                },
                success,
                summary: "command completed".to_owned(),
            })
            .expect("command event saves");
        }
        core.record_event(&SessionEvent::ToolEnd {
            session_id: session.id,
            tool_call: ToolCall {
                id: "read_file".to_owned(),
                name: ToolName::ReadFile,
                arguments: json!({ "path": "src/a.rs" }),
            },
            success: true,
            summary: "file read".to_owned(),
        })
        .expect("read event saves");

        assert_eq!(
            core.task_summary(session.id).expect("summary loads"),
            TaskSummary {
                changed_files: vec!["src/a.rs".to_owned(), "src/b.rs".to_owned()],
                file_changes: vec![
                    FileChangeSummary {
                        path: "src/a.rs".to_owned(),
                        kind: FileChangeKind::Modified,
                        lines_added: 1,
                        lines_removed: 1,
                    },
                    FileChangeSummary {
                        path: "src/b.rs".to_owned(),
                        kind: FileChangeKind::Created,
                        lines_added: 1,
                        lines_removed: 0,
                    },
                ],
                commands_run: 2,
                commands_succeeded: 1,
                commands_failed: 1,
                lines_added: 2,
                lines_removed: 1,
                git_branch: None,
                git_status: None,
                git_diff: None,
            }
        );

        assert_eq!(
            classify_file_change(None, "hello\n"),
            FileChangeKind::Created
        );
        assert_eq!(
            classify_file_change(Some("old\n"), ""),
            FileChangeKind::Deleted
        );
        assert_eq!(line_change_counts("a\nb\n", "a\nc\n"), (1, 1));
    }
    #[test]
    fn persists_chat_lifecycle() {
        let core = CoreService::in_memory().expect("core starts");
        let session = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/demo".to_owned(),
                message: "Explain this project".to_owned(),
                mode: Some(Mode::Ask),
                provider: Some("openai".to_owned()),
                model: Some("gpt-5.5".to_owned()),
                title: None,

                session_id: None,
                images: None,
            })
            .expect("chat starts");

        assert_eq!(session.status, SessionStatus::Running);
        assert_eq!(core.messages(session.id).expect("messages").len(), 1);
        core.record_tool_message(session.id, r#"{"path":"src/lib.rs"}"#)
            .expect("tool message saves");

        let result = core
            .complete_chat(session.id, "XCoding is a local coding agent.")
            .expect("chat completes");
        assert_eq!(result.session.status, SessionStatus::Done);
        assert_eq!(
            result.message.expect("assistant message").role,
            MessageRole::Assistant
        );
        let messages = core.messages(session.id).expect("messages");
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[1].role, MessageRole::Tool);
        assert_eq!(messages[2].role, MessageRole::Assistant);
    }
    #[test]
    fn branches_history_through_selected_assistant_message() {
        let root = std::env::temp_dir().join(format!(
            "xcoding-core-branch-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&root).expect("temporary directory");
        let core = CoreService::open(root.join("xcoding.db")).expect("core starts");
        let session = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/demo".to_owned(),
                message: "First question".to_owned(),
                mode: Some(Mode::Ask),
                provider: Some("openai".to_owned()),
                model: Some("test-model".to_owned()),
                title: Some("Original task".to_owned()),
                session_id: None,
                images: None,
            })
            .expect("chat starts");
        let first_user = core.messages(session.id).expect("first messages").remove(0);
        let tool_content = "tool-output-".repeat(30_000);
        let tool = core
            .record_tool_message(session.id, tool_content.clone())
            .expect("tool output saves");
        let first_assistant = core
            .complete_chat(session.id, "First answer")
            .expect("first answer saves")
            .message
            .expect("assistant message");
        core.start_chat(ChatParams {
            workspace_root: "D:/work/demo".to_owned(),
            message: "Second question".to_owned(),
            mode: None,
            provider: None,
            model: Some("test-model".to_owned()),
            title: None,
            session_id: Some(session.id),
            images: None,
        })
        .expect("second turn starts");
        core.complete_chat(session.id, "Second answer")
            .expect("second answer saves");

        let branch = core
            .branch_session(session.id, vec![first_assistant.id], Some("  Branch task  ".to_owned()))
            .expect("session branches");
        assert_ne!(branch.id, session.id);
        assert_eq!(branch.status, SessionStatus::Created);
        assert_eq!(branch.workspace_root, session.workspace_root);
        assert_eq!(branch.title.as_deref(), Some("Branch task"));

        let copied = core.messages(branch.id).expect("branch messages");
        assert_eq!(copied.len(), 3);
        assert_eq!(copied[0].role, MessageRole::User);
        assert_eq!(copied[0].content, first_user.content);
        assert_eq!(copied[0].created_at, first_user.created_at);
        assert_eq!(copied[1].role, MessageRole::Tool);
        assert_eq!(copied[1].created_at, tool.created_at);
        assert_eq!(
            core.history_message(branch.id, copied[1].id)
                .expect("copied tool message loads")
                .expect("copied tool message exists")
                .content,
            tool_content
        );
        assert_eq!(copied[2].role, MessageRole::Assistant);
        assert_eq!(copied[2].content, "First answer");
        assert_eq!(copied[2].created_at, first_assistant.created_at);
        assert_eq!(core.messages(session.id).expect("source messages").len(), 5);
        assert!(core
            .branch_session(session.id, vec![first_user.id], None)
            .is_err());
        drop(core);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn branches_selected_turns_and_skips_unselected_turns() {
        let core = CoreService::in_memory().expect("core starts");
        let session = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/demo".to_owned(),
                message: "Question one".to_owned(),
                mode: Some(Mode::Ask),
                provider: Some("openai".to_owned()),
                model: Some("test-model".to_owned()),
                title: Some("Original task".to_owned()),
                session_id: None,
                images: None,
            })
            .expect("first turn starts");
        let first_assistant = core
            .complete_chat(session.id, "Answer one")
            .expect("first turn completes")
            .message
            .expect("first assistant message");

        core.start_chat(ChatParams {
            workspace_root: "D:/work/demo".to_owned(),
            message: "Question two".to_owned(),
            mode: None,
            provider: None,
            model: Some("test-model".to_owned()),
            title: None,
            session_id: Some(session.id),
            images: None,
        })
        .expect("second turn starts");
        core.complete_chat(session.id, "Answer two")
            .expect("second turn completes");

        core.start_chat(ChatParams {
            workspace_root: "D:/work/demo".to_owned(),
            message: "Question three".to_owned(),
            mode: None,
            provider: None,
            model: Some("test-model".to_owned()),
            title: None,
            session_id: Some(session.id),
            images: None,
        })
        .expect("third turn starts");
        let third_assistant = core
            .complete_chat(session.id, "Answer three")
            .expect("third turn completes")
            .message
            .expect("third assistant message");

        let branch = core
            .branch_session(
                session.id,
                vec![first_assistant.id, third_assistant.id],
                Some("Selected turns".to_owned()),
            )
            .expect("selected turns branch");
        let copied = core.messages(branch.id).expect("branch messages");
        assert_eq!(copied.len(), 4);
        assert_eq!(
            copied
                .iter()
                .map(|message| message.content.as_str())
                .collect::<Vec<_>>(),
            vec!["Question one", "Answer one", "Question three", "Answer three"]
        );
        assert!(core.branch_session(session.id, Vec::new(), None).is_err());
    }

    #[test]
    fn forwards_lossless_history_and_notes_contracts() {
        let core = CoreService::in_memory().expect("core starts");
        let first = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/demo".to_owned(),
                message: "alpha unique".to_owned(),
                mode: Some(Mode::Ask),
                provider: Some("openai".to_owned()),
                model: Some("gpt-5.5".to_owned()),
                title: None,
                session_id: None,
                images: None,
            })
            .expect("first chat starts");
        core.complete_chat(first.id, "first answer")
            .expect("first chat completes");
        let continued = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/demo".to_owned(),
                message: "beta unique".to_owned(),
                mode: Some(Mode::Ask),
                provider: Some("openai".to_owned()),
                model: Some("gpt-5.5".to_owned()),
                title: None,
                session_id: Some(first.id),
                images: None,
            })
            .expect("follow-up starts");
        assert_eq!(continued.id, first.id);

        let other = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/other".to_owned(),
                message: "other unique".to_owned(),
                mode: Some(Mode::Ask),
                provider: Some("openai".to_owned()),
                model: Some("gpt-5.5".to_owned()),
                title: None,
                session_id: None,
                images: None,
            })
            .expect("other chat starts");

        let messages = core.messages(first.id).expect("messages");
        assert_eq!(messages.len(), 3);
        assert_eq!(core.message_count(first.id).unwrap(), 3);
        assert_eq!(
            core.history_page(first.id, 1, 1).unwrap()[0].content,
            "first answer"
        );
        assert!(matches!(
            core.history_page(first.id, 0, 0),
            Err(CoreError::Store(StoreError::InvalidInput(_)))
        ));
        assert!(matches!(
            core.history_page(first.id, 0, 101),
            Err(CoreError::Store(StoreError::InvalidInput(_)))
        ));
        assert_eq!(core.history_page(first.id, 0, 100).unwrap().len(), 3);
        assert!(matches!(
            core.search_history(first.id, "alpha", 0, 0),
            Err(CoreError::Store(StoreError::InvalidInput(_)))
        ));
        assert!(
            core.search_history(other.id, "alpha unique", 0, 10)
                .unwrap()
                .is_empty()
        );
        assert!(
            core.history_message(other.id, messages[0].id)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            core.history_message(first.id, messages[0].id)
                .unwrap()
                .expect("same session")
                .content,
            "alpha unique"
        );

        assert_eq!(core.create_context_window(first.id, 2).unwrap(), 1);
        assert_eq!(core.latest_context_window_start(first.id).unwrap(), 2);
        assert_eq!(core.context_windows(first.id).unwrap().len(), 1);
        assert_eq!(core.messages(first.id).unwrap().len(), 3);

        let note = core
            .save_local_memory("D:/work/demo", "demo note")
            .unwrap()
            .expect("note saved");
        assert!(
            core.local_memory("D:/work/other", note.id)
                .unwrap()
                .is_none()
        );
        assert!(
            core.search_local_memories("D:/work/other", "demo", 0, 10)
                .unwrap()
                .is_empty()
        );
        assert!(matches!(
            core.local_memories_page("D:/work/demo", 0, 101),
            Err(CoreError::Store(StoreError::InvalidInput(_)))
        ));
        let replaced = core
            .replace_local_memory("D:/work/demo", note.id, "updated note")
            .unwrap()
            .expect("note replaced");
        assert_eq!(replaced.content, "updated note");
        assert!(
            core.replace_local_memory("D:/work/demo", uuid::Uuid::new_v4(), "missing")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn desktop_session_details_return_bounded_history_pages() {
        let database =
            std::env::temp_dir().join(format!("xcoding-history-{}.db", uuid::Uuid::new_v4()));
        let attachments = database.with_file_name(format!(
            "{}.tool-outputs",
            database.file_stem().unwrap().to_string_lossy()
        ));
        let core = CoreService::open(&database).expect("core starts");
        let session = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/demo".to_owned(),
                message: "first message".to_owned(),
                mode: Some(Mode::Ask),
                provider: Some("openai".to_owned()),
                model: Some("test-model".to_owned()),
                title: None,
                session_id: None,
                images: None,
            })
            .expect("session starts");
        core.record_tool_message(session.id, "x".repeat(300 * 1024))
            .expect("large legacy tool output saves");
        for index in 0..54 {
            core.record_assistant_message(session.id, format!("answer {index}"))
                .expect("message saves");
        }

        let latest = core
            .session_display_detail(session.id, None, 50)
            .expect("latest display page loads");
        assert_eq!(latest.page.total_messages, 56);
        assert_eq!(latest.page.offset, 6);
        assert_eq!(latest.page.messages.len(), 50);
        let earlier = core
            .session_message_page(session.id, 0, 6)
            .expect("earlier display page loads");
        let large_output = earlier
            .messages
            .iter()
            .find(|message| message.content_bytes == (300 * 1024) as u64)
            .expect("large tool output is included in the earlier page");
        assert!(large_output.content.len() <= 16 * 1024 + 64);
        assert!(large_output.full_output_available);
        core.queue_follow_up(QueueFollowUpParams {
            session_id: session.id,
            text: "not started yet".to_owned(),
            images: Vec::new(),
            text_files: Vec::new(),
        })
        .expect("queued follow-up saves");
        core.mark_queued_follow_ups_not_started(session.id)
            .expect("queued follow-up becomes not started");
        let with_queue = core
            .session_display_detail(session.id, None, 50)
            .expect("display detail includes queue");
        assert_eq!(with_queue.follow_up_queue.len(), 1);
        assert_eq!(
            with_queue.follow_up_queue[0].status,
            FollowUpQueueStatus::NotStarted
        );
        drop(core);
        let _ = std::fs::remove_file(database);
        let _ = std::fs::remove_dir_all(attachments);
    }

    #[test]
    fn details_persist_events_restore_points_and_pending_actions() {
        let core = CoreService::in_memory().expect("core starts");
        let session = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/demo".to_owned(),
                message: "Update the configuration".to_owned(),
                mode: Some(Mode::Ask),
                provider: Some("openai".to_owned()),
                model: Some("gpt-5.5".to_owned()),
                title: None,

                session_id: None,
                images: None,
            })
            .expect("chat starts");
        let action = core
            .create_pending_action(
                session.id,
                ToolCall {
                    id: "patch_1".to_owned(),
                    name: ToolName::ApplyPatch,
                    arguments: json!({ "path": "settings.txt" }),
                },
            )
            .expect("pending action saves");
        let restore_point = core
            .create_restore_point(session.id, "settings.txt", Some("old"), "new")
            .expect("restore point saves");
        core.record_event(&SessionEvent::Plan {
            session_id: session.id,
            steps: vec![PlanStep {
                id: "inspect".to_owned(),
                description: "Inspect settings".to_owned(),
                status: PlanStepStatus::InProgress,
            }],
        })
        .expect("event saves");
        core.pause_chat(session.id).expect("chat pauses");

        let detail = core.session_detail(session.id).expect("detail loads");
        assert_eq!(detail.messages.len(), 1);
        assert_eq!(detail.pending_actions, vec![action.clone()]);
        assert_eq!(detail.restore_points, vec![restore_point]);
        assert_eq!(detail.events.len(), 1);

        let cancelled = core
            .cancel_session(session.id, None)
            .expect("paused session cancels");
        assert_eq!(cancelled.status, SessionStatus::Cancelled);
        assert!(
            core.is_session_cancelled(session.id)
                .expect("cancelled flag loads")
        );
        assert_eq!(
            core.session_detail(session.id)
                .expect("cancelled session detail loads")
                .pending_actions[0]
                .status,
            PendingActionStatus::Rejected
        );
        assert!(matches!(
            core.resolve_pending_action(session.id, action.id, true),
            Err(CoreError::InvalidInput(_))
        ));
        assert!(matches!(
            core.cancel_session(session.id, None),
            Err(CoreError::InvalidInput(_))
        ));
    }

    #[test]
    fn replays_major_steps_from_persisted_events() {
        let core = CoreService::in_memory().expect("core starts");
        let session = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/demo".to_owned(),
                message: "Inspect settings".to_owned(),
                mode: Some(Mode::Ask),
                provider: Some("openai".to_owned()),
                model: Some("gpt-5.5".to_owned()),
                title: None,

                session_id: None,
                images: None,
            })
            .expect("chat starts");
        core.record_event(&SessionEvent::Plan {
            session_id: session.id,
            steps: vec![PlanStep {
                id: "inspect".to_owned(),
                description: "Inspect settings".to_owned(),
                status: PlanStepStatus::InProgress,
            }],
        })
        .expect("plan event");
        core.record_event(&SessionEvent::ToolStart {
            session_id: session.id,
            tool_call: ToolCall {
                id: "tool_1".to_owned(),
                name: ToolName::ListDir,
                arguments: json!({ "path": "." }),
            },
            summary: "List root".to_owned(),
        })
        .expect("tool start");
        core.record_event(&SessionEvent::ToolEnd {
            session_id: session.id,
            tool_call: ToolCall {
                id: "tool_1".to_owned(),
                name: ToolName::ListDir,
                arguments: json!({ "path": "." }),
            },
            success: true,
            summary: "Listed .".to_owned(),
        })
        .expect("tool end");
        let completed = core
            .complete_chat(session.id, "Found settings module.")
            .expect("chat completes");
        core.record_event(&SessionEvent::MessageCompleted {
            session_id: session.id,
            message: completed.message.expect("assistant message"),
        })
        .expect("message completed event");

        let replay = core.session_replay(session.id).expect("replay loads");
        assert_eq!(replay.session.id, session.id);
        assert!(!replay.events.is_empty());
        assert!(replay.steps.iter().any(|step| step.kind == "plan"));
        assert!(replay.steps.iter().any(|step| step.kind == "tool_start"));
        assert!(replay.steps.iter().any(|step| step.kind == "tool_end"));
        assert!(
            replay
                .steps
                .iter()
                .any(|step| step.kind == "assistant_message")
        );
    }

    #[test]
    fn cancel_running_session_is_visible_to_pollers() {
        let core = CoreService::in_memory().expect("core starts");
        let session = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/demo".to_owned(),
                message: "long running task".to_owned(),
                mode: Some(Mode::Ask),
                provider: Some("openai".to_owned()),
                model: Some("gpt-5.5".to_owned()),
                title: None,

                session_id: None,
                images: None,
            })
            .expect("chat starts");
        assert!(!core.is_session_cancelled(session.id).expect("status loads"));
        let cancelled = core
            .cancel_session(session.id, None)
            .expect("running session cancels");
        assert_eq!(cancelled.status, SessionStatus::Cancelled);
        assert!(core.is_session_cancelled(session.id).expect("status loads"));
        let completed = core
            .complete_chat(session.id, "should not land")
            .expect("complete becomes no-op after cancel");
        assert_eq!(completed.session.status, SessionStatus::Cancelled);
        assert!(completed.message.is_none());
        assert_eq!(
            core.fail_chat(session.id)
                .expect("fail becomes no-op after cancel")
                .status,
            SessionStatus::Cancelled
        );
    }
    #[test]
    fn continues_finished_session_with_follow_up() {
        let core = CoreService::in_memory().expect("core starts");
        let session = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/demo".to_owned(),
                message: "Explain this project".to_owned(),
                mode: Some(Mode::Ask),
                provider: Some("openai".to_owned()),
                model: Some("gpt-5.5".to_owned()),
                title: None,
                session_id: None,
                images: None,
            })
            .expect("chat starts");
        core.complete_chat(session.id, "First answer.")
            .expect("first turn completes");

        let continued = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/demo".to_owned(),
                message: "What about the CLI?".to_owned(),
                mode: None,
                provider: None,
                model: None,
                title: None,
                session_id: Some(session.id),
                images: None,
            })
            .expect("follow-up continues");

        assert_eq!(continued.id, session.id);
        assert_eq!(continued.status, SessionStatus::Running);
        let messages = core.messages(session.id).expect("messages");
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[2].role, MessageRole::User);
        assert_eq!(messages[2].content, "What about the CLI?");

        let blocked = core.start_chat(ChatParams {
            workspace_root: "D:/work/demo".to_owned(),
            message: "again".to_owned(),
            mode: None,
            provider: None,
            model: None,
            title: None,
            session_id: Some(session.id),
            images: None,
        });
        assert!(blocked.is_err(), "running session cannot continue again");

        core.complete_chat(session.id, "Second answer.")
            .expect("second turn completes");
        let wrong_workspace = core.start_chat(ChatParams {
            workspace_root: "D:/other".to_owned(),
            message: "nope".to_owned(),
            mode: None,
            provider: None,
            model: None,
            title: None,
            session_id: Some(session.id),
            images: None,
        });
        assert!(wrong_workspace.is_err(), "workspace mismatch rejected");
    }

    #[test]
    fn records_partial_assistant_output_while_cancelled() {
        let core = CoreService::in_memory().expect("core starts");
        let session = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/demo".to_owned(),
                message: "Hello".to_owned(),
                mode: Some(Mode::Ask),
                provider: Some("openai".to_owned()),
                model: Some("gpt-5.5".to_owned()),
                title: None,
                session_id: None,
                images: None,
            })
            .expect("chat starts");
        core.cancel_session(session.id, Some("Partial answer before cancel"))
            .expect("cancel");
        let messages = core.messages(session.id).expect("messages");
        assert!(
            messages.iter().any(|message| {
                message.role == MessageRole::Assistant
                    && message.content == "Partial answer before cancel"
            }),
            "partial assistant text must remain in transcript"
        );
        assert_eq!(
            core.session(session.id).expect("session").status,
            SessionStatus::Cancelled
        );
    }

    #[test]
    fn continues_finished_session_can_switch_model() {
        let core = CoreService::in_memory().expect("core starts");
        let session = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/demo".to_owned(),
                message: "Explain this project".to_owned(),
                mode: Some(Mode::Ask),
                provider: Some("openai".to_owned()),
                model: Some("gpt-5.5".to_owned()),
                title: None,
                session_id: None,
                images: None,
            })
            .expect("chat starts");
        core.complete_chat(session.id, "First answer.")
            .expect("first turn completes");

        let continued = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/demo".to_owned(),
                message: "Use a different model".to_owned(),
                mode: None,
                provider: None,
                model: Some("grok-4.5".to_owned()),
                title: None,
                session_id: Some(session.id),
                images: None,
            })
            .expect("follow-up continues");

        assert_eq!(continued.id, session.id);
        assert_eq!(continued.model, "grok-4.5");
        assert_eq!(core.session(session.id).expect("session").model, "grok-4.5");
    }

    #[test]
    fn continues_cancelled_session_after_interrupt() {
        let core = CoreService::in_memory().expect("core starts");
        let session = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/demo".to_owned(),
                message: "First".to_owned(),
                mode: Some(Mode::Ask),
                provider: Some("openai".to_owned()),
                model: Some("gpt-5.5".to_owned()),
                title: None,
                session_id: None,
                images: None,
            })
            .expect("chat starts");
        core.cancel_session(session.id, None).expect("interrupt");
        assert!(
            core.is_session_cancelled(session.id).expect("flag"),
            "cancel probe marked"
        );

        let continued = core
            .start_chat(ChatParams {
                workspace_root: "D:/work/demo".to_owned(),
                message: "Steer this way".to_owned(),
                mode: None,
                provider: None,
                model: None,
                title: None,
                session_id: Some(session.id),
                images: None,
            })
            .expect("cancelled session can be steered");
        assert_eq!(continued.id, session.id);
        assert_eq!(continued.status, SessionStatus::Running);
        assert!(
            !core.is_session_cancelled(session.id).expect("flag cleared"),
            "cancel probe cleared on continue"
        );
    }
}
