//! Shared JSON-RPC contracts for XCoding clients and the Rust core.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use uuid::Uuid;

pub const JSON_RPC_VERSION: &str = "2.0";
pub const DEFAULT_MAX_PROVIDER_RETRIES: u32 = 6;
pub const MIN_MAX_PROVIDER_RETRIES: u32 = 0;
pub const MAX_MAX_PROVIDER_RETRIES: u32 = 999;
pub const DEFAULT_PROVIDER_RETRY_RULES: &[&str] = &[
    "rate_limit_exceeded:",
    "gateway_concurrency_limit:",
    "upstream_error:",
    "not allowed to use channel {{any}}(allowed:",
    "temporarily unavailable",
];
pub const DEFAULT_PROVIDER_INTERRUPT_RULES: &[&str] = &[
    "will reset at {{timestamp}}",
    "resets at {{timestamp}}",
    "将在 {{timestamp}}",
    "context_length_exceeded",
    "model_context_window_exceeded",
    "context window",
    "context length",
    "maximum context",
    "too many tokens",
    "exceeds {{any}} token",
    "exceeds {{any}} context",
    "tool result {{any}} no matching tool use",
    "tool result {{any}} no matching tool_use",
    "tool result {{any}} matching tool call",
    "unsupported model",
    "model not found",
    "unknown model",
    "model does not exist",
    "not supported by any configured account",
    "not supported by any account",
    "invalid_request_error: rate_limit_exceeded is not a valid parameter",
    "invalid_api_key",
    "insufficient_quota",
    "<!doctype html",
    "<html",
    "cloudflare",
    "cf-ray",
    "attention required",
    "just a moment",
    "web application firewall",
];
pub const DEFAULT_MAX_TOOL_ROUNDS: u32 = 16;
pub const MIN_MAX_TOOL_ROUNDS: u32 = 1;
pub const MAX_MAX_TOOL_ROUNDS: u32 = 1024;
pub const DEFAULT_CIRCUIT_FAILURE_THRESHOLD: u32 = 3;
pub const MIN_CIRCUIT_FAILURE_THRESHOLD: u32 = 1;
pub const MAX_CIRCUIT_FAILURE_THRESHOLD: u32 = 10;
pub const DEFAULT_STREAM_FIRST_EVENT_TIMEOUT_SECS: u64 = 120;
pub const MIN_STREAM_FIRST_EVENT_TIMEOUT_SECS: u64 = 1;
pub const MAX_STREAM_FIRST_EVENT_TIMEOUT_SECS: u64 = 120;
pub const DEFAULT_STREAM_IDLE_TIMEOUT_SECS: u64 = 180;
pub const MIN_STREAM_IDLE_TIMEOUT_SECS: u64 = 60;
pub const MAX_STREAM_IDLE_TIMEOUT_SECS: u64 = 600;
pub const DEFAULT_NON_STREAM_TIMEOUT_SECS: u64 = 600;
pub const DEFAULT_MODEL_CALL_LOG_RETENTION_DAYS: u32 = 30;
pub const MIN_NON_STREAM_TIMEOUT_SECS: u64 = 60;
pub const MAX_NON_STREAM_TIMEOUT_SECS: u64 = 1_200;
pub const DEFAULT_CIRCUIT_RECOVERY_SUCCESS_THRESHOLD: u32 = 2;
pub const MIN_CIRCUIT_RECOVERY_SUCCESS_THRESHOLD: u32 = 1;
pub const MAX_CIRCUIT_RECOVERY_SUCCESS_THRESHOLD: u32 = 20;
pub const DEFAULT_CIRCUIT_RECOVERY_WAIT_SECS: u64 = 60;
pub const MIN_CONTEXT_WINDOW_TOKENS: usize = 1_024;
pub const MAX_CONTEXT_WINDOW_TOKENS: usize = 10_000_000;
pub const DEFAULT_CONTEXT_COMPACTION_THRESHOLD_PERCENT: u32 = 80;
pub const MIN_CONTEXT_COMPACTION_THRESHOLD_PERCENT: u32 = 50;
pub const MAX_CONTEXT_COMPACTION_THRESHOLD_PERCENT: u32 = 95;
pub const MIN_CIRCUIT_RECOVERY_WAIT_SECS: u64 = 30;
pub const MAX_CIRCUIT_RECOVERY_WAIT_SECS: u64 = 120;
pub const DEFAULT_CIRCUIT_ERROR_RATE_THRESHOLD_PERCENT: u32 = 60;
pub const MIN_CIRCUIT_ERROR_RATE_THRESHOLD_PERCENT: u32 = 1;
pub const MAX_CIRCUIT_ERROR_RATE_THRESHOLD_PERCENT: u32 = 100;
pub const DEFAULT_CIRCUIT_MIN_REQUEST_COUNT: u32 = 10;
pub const MIN_CIRCUIT_MIN_REQUEST_COUNT: u32 = 1;
pub const MAX_CIRCUIT_MIN_REQUEST_COUNT: u32 = 100;
pub const MAX_CUSTOM_INSTRUCTIONS_CHARS: usize = 4_000;
pub const MAX_PROVIDER_KEY_WEIGHT: u32 = 1_000;
pub const MAX_PROVIDER_KEY_PRIORITY: u32 = 1_000;
/// Default loopback port for the in-process local relay.
pub const DEFAULT_LOCAL_RELAY_PORT: u16 = 17821;
pub const MIN_LOCAL_RELAY_PORT: u16 = 1_024;
pub const MAX_LOCAL_RELAY_PORT: u16 = 65_535;
pub const MAX_LOCAL_MEMORY_CHARS: usize = 600;
pub const MIN_CONTEXT_TOOL_LIMIT: usize = 1;
pub const MAX_CONTEXT_TOOL_LIMIT: usize = 100;
/// Safety bound only; the model decides how many steps a plan actually needs.
pub const MAX_PLAN_STEPS: usize = 20;
pub const MAX_PLAN_STEP_DESCRIPTION_CHARS: usize = 200;
pub const DEFAULT_PERSONALITY: &str = "default";
/// Reply tones accepted by `UserConfig::personality`.
pub const PERSONALITY_OPTIONS: [&str; 5] =
    ["default", "pragmatic", "friendly", "concise", "teaching"];

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    pub id: Value,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

impl JsonRpcRequest {
    pub fn new(id: Value, method: impl Into<String>, params: Value) -> Self {
        Self {
            jsonrpc: JSON_RPC_VERSION.to_owned(),
            id,
            method: method.into(),
            params,
        }
    }

    pub fn is_valid_version(&self) -> bool {
        self.jsonrpc == JSON_RPC_VERSION
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(untagged)]
pub enum JsonRpcResponse {
    Success {
        jsonrpc: String,
        id: Value,
        result: Value,
    },
    Failure {
        jsonrpc: String,
        id: Value,
        error: RpcError,
    },
}

impl JsonRpcResponse {
    pub fn success<T: Serialize>(id: Value, result: T) -> Self {
        Self::Success {
            jsonrpc: JSON_RPC_VERSION.to_owned(),
            id,
            result: serde_json::to_value(result).expect("protocol result must serialize"),
        }
    }

    pub fn failure(id: Value, error: RpcError) -> Self {
        Self::Failure {
            jsonrpc: JSON_RPC_VERSION.to_owned(),
            id,
            error,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct JsonRpcNotification<TParams = Value> {
    pub jsonrpc: String,
    pub method: String,
    pub params: TParams,
}

impl<TParams> JsonRpcNotification<TParams> {
    pub fn new(method: impl Into<String>, params: TParams) -> Self {
        Self {
            jsonrpc: JSON_RPC_VERSION.to_owned(),
            method: method.into(),
            params,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct RpcError {
    pub code: i32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl RpcError {
    pub fn parse_error(message: impl Into<String>) -> Self {
        Self {
            code: -32700,
            message: message.into(),
            data: None,
        }
    }

    pub fn invalid_request(message: impl Into<String>) -> Self {
        Self {
            code: -32600,
            message: message.into(),
            data: None,
        }
    }

    pub fn method_not_found(method: impl Into<String>) -> Self {
        Self {
            code: -32601,
            message: format!("method not found: {}", method.into()),
            data: None,
        }
    }

    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self {
            code: -32602,
            message: message.into(),
            data: None,
        }
    }

    pub fn provider_error(message: impl Into<String>) -> Self {
        Self {
            code: 1101,
            message: message.into(),
            data: None,
        }
    }

    pub fn sensitive_content_blocked(category: &str, location: &str, provider: &str) -> Self {
        Self {
            code: 1102,
            message: format!(
                "relay provider `{provider}` blocked sensitive content: category={category}, location={location}; 请移除敏感内容或切换到可信供应商"
            ),
            data: Some(serde_json::json!({
                "code": "sensitive_content_blocked",
                "category": category,
                "location": location,
                "provider": provider,
                "action": "remove_secret_or_use_trusted_provider",
            })),
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self {
            code: -32000,
            message: message.into(),
            data: None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Ask,
    AutoEdit,
    FullAuto,
}

impl Default for Mode {
    fn default() -> Self {
        Self::Ask
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Created,
    Running,
    NeedUser,
    Done,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum MessageRole {
    System,
    User,
    Assistant,
    Tool,
}

impl MessageRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Tool => "tool",
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ToolName {
    ListDir,
    ReadFile,
    SearchCode,
    LoadSkill,
    ApplyPatch,
    RunCommand,
    GitStatus,
    GitDiff,
    GitLog,
    GitShow,
    GitAdd,
    GitCommit,
    GitPush,
    GitFetch,
    GitPull,
    /// Read the desktop side-browser URL/title/visibility snapshot.
    BrowserState,
    /// Replace the turn plan with model-authored steps.
    UpdatePlan,
    /// Start a fresh model context window while retaining durable history.
    NewContext,
    /// List messages from the current session's durable history.
    HistoryList,
    /// Read one message from the current session's durable history.
    HistoryRead,
    /// Search messages in the current session's durable history.
    HistorySearch,
    /// List durable notes for the current workspace.
    NotesList,
    /// Read one durable note from the current workspace.
    NotesRead,
    /// Search durable notes in the current workspace.
    NotesSearch,
    /// Append a durable note for the current workspace.
    NotesAppend,
    /// Replace one durable note in the current workspace.
    NotesWrite,
    /// External MCP tool (`mcp__server__tool` at the provider layer).
    Mcp,
}

impl ToolName {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ListDir => "list_dir",
            Self::ReadFile => "read_file",
            Self::SearchCode => "search_code",
            Self::LoadSkill => "load_skill",
            Self::ApplyPatch => "apply_patch",
            Self::RunCommand => "run_command",
            Self::GitStatus => "git_status",
            Self::GitDiff => "git_diff",
            Self::GitLog => "git_log",
            Self::GitShow => "git_show",
            Self::GitAdd => "git_add",
            Self::GitCommit => "git_commit",
            Self::GitPush => "git_push",
            Self::GitFetch => "git_fetch",
            Self::GitPull => "git_pull",
            Self::BrowserState => "browser_state",
            Self::UpdatePlan => "update_plan",
            Self::NewContext => "new_context",
            Self::HistoryList => "history_list",
            Self::HistoryRead => "history_read",
            Self::HistorySearch => "history_search",
            Self::NotesList => "notes_list",
            Self::NotesRead => "notes_read",
            Self::NotesSearch => "notes_search",
            Self::NotesAppend => "notes_append",
            Self::NotesWrite => "notes_write",
            Self::Mcp => "mcp",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: ToolName,
    pub arguments: Value,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum PendingActionStatus {
    Pending,
    Approved,
    Rejected,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct PendingAction {
    pub id: Uuid,
    pub session_id: Uuid,
    pub tool_call: ToolCall,
    pub status: PendingActionStatus,
    pub created_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct PatchPreview {
    pub path: String,
    pub file_existed: bool,
    pub old_text: String,
    pub new_text: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct RestorePoint {
    pub id: Uuid,
    pub session_id: Uuid,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub applied_text: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct WorkspaceConfig {
    pub workspace_root: String,
    pub mode: Mode,
    pub provider: String,
    pub model: String,
    /// Extra auto-edit command allowlist patterns from `.xcoding/command-allowlist`.
    #[serde(default)]
    pub command_allowlist: Vec<String>,
    /// Workspace command denylist patterns from `.xcoding/command-denylist`.
    #[serde(default)]
    pub command_denylist: Vec<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FileChangeKind {
    Created,
    Modified,
    Deleted,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct FileChangeSummary {
    pub path: String,
    pub kind: FileChangeKind,
    pub lines_added: u32,
    pub lines_removed: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct TaskSummary {
    pub changed_files: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub file_changes: Vec<FileChangeSummary>,
    pub commands_run: u32,
    pub commands_succeeded: u32,
    pub commands_failed: u32,
    #[serde(default)]
    pub lines_added: u32,
    #[serde(default)]
    pub lines_removed: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_diff: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct PersistedSessionEvent {
    pub id: Uuid,
    pub session_id: Uuid,
    pub event: SessionEvent,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct SessionDetail {
    pub session: Session,
    pub messages: Vec<Message>,
    pub pending_actions: Vec<PendingAction>,
    pub restore_points: Vec<RestorePoint>,
    pub events: Vec<PersistedSessionEvent>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct SessionMessagePreview {
    pub id: Uuid,
    pub session_id: Uuid,
    pub role: MessageRole,
    pub content: String,
    pub created_at: DateTime<Utc>,
    pub content_bytes: u64,
    pub full_output_available: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct SessionMessagePage {
    pub messages: Vec<SessionMessagePreview>,
    pub offset: usize,
    pub total_messages: usize,
    pub has_older_messages: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct SessionDisplayDetail {
    pub session: Session,
    pub page: SessionMessagePage,
    pub pending_actions: Vec<PendingAction>,
    pub restore_points: Vec<RestorePoint>,
    pub events: Vec<PersistedSessionEvent>,
    pub follow_up_queue: Vec<FollowUpQueueEntry>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ProviderCallReport {
    pub date: String,
    pub provider_id: String,
    pub provider_name: String,
    pub success_count: u64,
    pub failure_count: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct KeyCallReport {
    pub date: String,
    pub provider_id: String,
    pub provider_name: String,
    pub key_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_hint: Option<String>,
    pub success_count: u64,
    pub failure_count: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ModelCallReportEntry {
    pub date: String,
    pub model: String,
    pub success_count: u64,
    pub failure_count: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ModelCallReport {
    pub providers: Vec<ProviderCallReport>,
    pub keys: Vec<KeyCallReport>,
    pub models: Vec<ModelCallReportEntry>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PlanStepStatus {
    Pending,
    InProgress,
    Done,
}

impl PlanStepStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::InProgress => "in_progress",
            Self::Done => "done",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct PlanStep {
    pub id: String,
    pub description: String,
    /// Absent in plans persisted before model-authored plans existed.
    #[serde(default = "default_plan_step_status")]
    pub status: PlanStepStatus,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Session {
    pub id: Uuid,
    pub workspace_root: String,
    pub mode: Mode,
    pub provider: String,
    pub model: String,
    pub status: SessionStatus,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Message {
    pub id: Uuid,
    pub session_id: Uuid,
    pub role: MessageRole,
    pub content: String,
    pub created_at: DateTime<Utc>,
}

/// Persisted compact summary of an early session-message prefix.
///
/// The original messages remain in the `messages` table for replay. This record
/// only controls which history is sent to the provider on later turns.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct ContextCompaction {
    pub session_id: Uuid,
    pub summary: String,
    pub compacted_message_count: usize,
    pub updated_at: DateTime<Utc>,
}

/// One lossless context-window boundary for a session.
///
/// Stored history is never rewritten. Later turns skip messages before
/// `start_message_count` when assembling the provider request.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct ContextWindow {
    pub session_id: Uuid,
    pub window_index: usize,
    pub start_message_count: usize,
    pub created_at: DateTime<Utc>,
}

/// A durable fact distilled from a finished turn, scoped to one workspace.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct LocalMemory {
    pub id: Uuid,
    pub workspace_root: String,
    pub content: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct MemoryCitation {
    pub id: Uuid,
    pub content: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct ProviderAuthStatus {
    pub ready: bool,
    pub has_api_key: bool,
    pub base_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_hint: Option<String>,
    pub message: String,
}

/// Runtime rotation state for one configured provider credential. Built for the
/// settings view, so it carries only the masked hint and never the secret.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct ProviderKeyStatus {
    pub provider_id: String,
    pub provider_name: String,
    pub key_id: String,
    pub label: String,
    /// Masked key with the first and last five characters visible, or `env`
    /// when the value comes from the environment instead of the configuration
    /// file.
    pub key_hint: String,
    pub weight: u32,
    pub priority: u32,
    pub enabled: bool,
    /// One of `ready`, `rejected`, `rate_limited`, `unstable`, `disabled`.
    pub state: String,
    /// Remaining cooldown in seconds for the time-based blocks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cooldown_secs: Option<u64>,
    /// Turns this process completed with this credential.
    pub success_count: u64,
    /// Attempts this process failed with this credential.
    pub failure_count: u64,
}

/// Runtime state of one model route, aggregated over that provider's credentials.
/// Built for the settings view: no secrets, only masked-free identifiers.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct ModelRouteStatus {
    /// Normalized model id this route belongs to.
    pub model: String,
    pub provider_id: String,
    pub provider_name: String,
    pub weight: u32,
    pub enabled: bool,
    /// Upstream model id actually requested from this provider.
    pub effective_model: String,
    /// One of `ready`, `disabled`, `unknown_provider`, `no_credential`,
    /// `blocked`, `cooling_down`, or `trust_mismatch`.
    pub state: String,
    /// Credentials of this provider currently usable for the route.
    pub usable_key_count: u32,
    /// Turns this process completed through this route's provider.
    pub success_count: u64,
    /// Attempts this process failed through this route's provider.
    pub failure_count: u64,
}

/// One model entry from an OpenAI-compatible `/models` response.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ProviderModel {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owned_by: Option<String>,
}

/// Result of listing models from the configured cloud provider.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ListModelsResult {
    pub models: Vec<ProviderModel>,
    pub base_url: String,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderWireApi {
    #[default]
    ChatCompletions,
    Responses,
    AnthropicMessages,
}

/// Trust boundary for an OpenAI-compatible endpoint.
/// Unknown/legacy entries default to Relay so they cannot silently gain trust.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderTrustLevel {
    Local,
    Official,
    #[default]
    Relay,
}

/// How provider HTTP traffic reaches the network.
/// `System` keeps the OS/environment proxy settings, which is the historical behaviour.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HttpProxyMode {
    /// Ignore every proxy and always connect directly.
    Off,
    /// Follow Windows Internet Settings / macOS system config / `HTTP(S)_PROXY` env vars.
    #[default]
    System,
    /// Always use `UserConfig::http_proxy_url`.
    Custom,
}

/// Vision delegate configuration for models without native vision support.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct VisionDelegateConfig {
    /// Whether vision delegation is enabled.
    #[serde(default)]
    pub enabled: bool,
    /// Provider id to use for vision (e.g., "openai").
    #[serde(default)]
    pub provider_id: String,
    /// Vision model id (e.g., "gpt-4o").
    #[serde(default)]
    pub model: String,
    /// Timeout for vision model calls in seconds.
    #[serde(default = "default_vision_timeout")]
    pub timeout_seconds: u64,
}

fn default_vision_timeout() -> u64 {
    30
}

/// Model capability flags for vision support detection.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct ModelCapabilities {
    /// Whether the model natively supports image inputs.
    #[serde(default)]
    pub supports_vision: bool,
}

/// One OpenAI-compatible cloud provider endpoint in Desktop settings.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct ProviderApiKey {
    /// Stable identifier used by runtime health tracking and UI updates.
    pub id: String,
    /// Human-readable account label; never use the secret as a label.
    #[serde(default)]
    pub label: String,
    /// Full API key. Never log this value.
    pub key: String,
    /// Relative share in the provider's smooth weighted rotation.
    #[serde(default = "default_provider_key_weight")]
    pub weight: u32,
    /// Highest-priority usable keys are selected before lower-priority keys.
    /// Keys with the same priority continue to use smooth weighted rotation.
    #[serde(default = "default_provider_key_priority")]
    pub priority: u32,
    /// Disabled keys remain configured but are excluded from rotation.
    #[serde(default = "default_provider_key_enabled")]
    pub enabled: bool,
}

fn default_provider_key_weight() -> u32 {
    1
}

fn default_provider_key_priority() -> u32 {
    1
}

fn default_provider_key_enabled() -> bool {
    true
}

/// One OpenAI-compatible cloud provider endpoint in Desktop settings.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct CloudProviderConfig {
    pub id: String,
    /// Display name shown in the Desktop provider manager.
    pub name: String,
    /// OpenAI-compatible API host without a trailing `/v1` suffix.
    pub base_url: String,
    /// HTTP request/stream protocol used by this provider.
    #[serde(default)]
    pub wire_api: ProviderWireApi,
    /// Trust boundary used for sensitive-data routing and fallback isolation.
    #[serde(default)]
    pub trust_level: ProviderTrustLevel,
    /// Full API key when configured. Never log this value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Multiple accounts for this endpoint. When present, this takes precedence
    /// over the legacy single `api_key` field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub api_keys: Vec<ProviderApiKey>,
    /// Optional user-facing remark for this provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// One provider share for a single logical model. Several routes of the same
/// model spread that model's turns across independent providers, and each route
/// may rename the model for its own endpoint.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ModelRoute {
    /// Id of a provider in `UserConfig::providers`.
    pub provider_id: String,
    /// Relative share in the model's smooth weighted provider rotation.
    #[serde(default = "default_provider_key_weight")]
    pub weight: u32,
    /// Disabled routes stay configured but are excluded from the rotation.
    #[serde(default = "default_provider_key_enabled")]
    pub enabled: bool,
    /// Upstream model id to request from this provider when its catalog uses a
    /// different alias than the selected model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_override: Option<String>,
}

/// User-level Desktop/CLI preferences stored under `~/.xcoding/config.json`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct UserConfig {
    /// UI locale: `en` or `zh-CN`.
    #[serde(default = "default_locale")]
    pub locale: String,
    #[serde(default)]
    pub mode: Mode,
    /// Extra instructions appended to the system prompt for every session on this machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_instructions: Option<String>,
    /// Default reply tone: `default` | `pragmatic` | `friendly` | `concise` | `teaching`.
    #[serde(default = "default_personality")]
    pub personality: String,
    /// Whether finished turns may distill durable facts into local memory.
    #[serde(default, skip_serializing_if = "is_false")]
    pub local_memory_enabled: bool,
    /// Whether turns that called MCP tools may also produce local memory.
    #[serde(default = "default_tool_memory_enabled")]
    pub tool_memory_enabled: bool,
    /// Technical provider id used by sessions (currently always openai-compatible).
    #[serde(default = "default_provider")]
    pub provider: String,
    /// Model id used by sessions. Empty until the user picks one; there is no fallback default.
    #[serde(default)]
    pub model: String,
    /// Selected reasoning effort for compatible models.
    #[serde(default = "default_reasoning_effort")]
    pub reasoning_effort: String,
    /// User-configurable reasoning effort values shown in the desktop selectors.
    #[serde(default = "default_reasoning_efforts")]
    pub reasoning_efforts: Vec<String>,
    /// Retries after the initial failed request for one provider before trying a backup provider.
    #[serde(default = "default_max_provider_retries")]
    pub max_provider_retries: u32,
    /// Case-insensitive message fragments that make a provider failure retryable.
    #[serde(default = "default_provider_retry_rules")]
    pub provider_retry_rules: Vec<String>,
    /// Rules that suppress ordinary retries and keep the failure on its dedicated path.
    #[serde(default = "default_provider_interrupt_rules")]
    pub provider_interrupt_rules: Vec<String>,
    /// Whether XCoding may switch to another configured provider after the active provider fails.
    #[serde(default = "default_provider_fallback_enabled")]
    pub provider_fallback_enabled: bool,
    /// Maximum model↔tool interaction rounds for one user turn before the agent stops.
    #[serde(default = "default_max_tool_rounds")]
    pub max_tool_rounds: u32,
    /// Consecutive failed turns that open a provider circuit.
    #[serde(default = "default_circuit_failure_threshold")]
    pub circuit_failure_threshold: u32,
    /// Maximum wait for the first stream event, including the initial response setup.
    #[serde(default = "default_stream_first_event_timeout_secs")]
    pub stream_first_event_timeout_secs: u64,
    /// Maximum gap between stream events after the first event is received.
    #[serde(default = "default_stream_idle_timeout_secs")]
    pub stream_idle_timeout_secs: u64,
    /// Reserved for future non-streaming provider calls; streaming chat does not use this yet.
    #[serde(default = "default_non_stream_timeout_secs")]
    pub non_stream_timeout_secs: u64,
    /// Number of days to retain model call audit logs.
    #[serde(default = "default_model_call_log_retention_days")]
    pub model_call_log_retention_days: u32,
    #[serde(default)]
    pub record_model_requests: bool,
    /// Successful half-open turns required before a provider circuit closes.
    #[serde(default = "default_circuit_recovery_success_threshold")]
    pub circuit_recovery_success_threshold: u32,
    /// Seconds a tripped provider circuit remains open before a half-open probe.
    #[serde(default = "default_circuit_recovery_wait_secs")]
    pub circuit_recovery_wait_secs: u64,
    /// Failure rate percentage that can open a circuit once enough requests were sampled.
    #[serde(default = "default_circuit_error_rate_threshold_percent")]
    pub circuit_error_rate_threshold_percent: u32,
    /// Minimum number of completed provider turns used for failure-rate circuit evaluation.
    #[serde(default = "default_circuit_min_request_count")]
    pub circuit_min_request_count: u32,
    /// Active OpenAI-compatible API host without a trailing `/v1` suffix.
    #[serde(default = "default_base_url")]
    pub base_url: String,
    /// Active API key when configured. Never log this value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Managed cloud providers. At most one is active via `active_provider_id`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<CloudProviderConfig>,
    /// Id of the currently enabled cloud provider in `providers`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_provider_id: Option<String>,
    /// Last project path opened in Desktop (agent workspace root).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_workspace_root: Option<String>,
    /// Parent directory where Desktop creates new projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_home: Option<String>,
    /// Project paths removed from the Desktop project area (folders are kept on disk).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_project_paths: Vec<String>,
    /// Whether tightly constrained PowerShell requests to loopback HTTP APIs may run without a high-risk prompt.
    #[serde(default, skip_serializing_if = "is_false")]
    pub skip_local_api_confirmation: bool,
    /// Per-model context window overrides keyed by normalized (trimmed, lowercased) model id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_context_windows: BTreeMap<String, usize>,
    /// Percentage of the configured model context window at which pre-compaction starts.
    #[serde(default = "default_context_compaction_threshold_percent")]
    pub context_compaction_threshold_percent: u32,
    /// When true, older history is summarized into a compact handoff. The default
    /// lossless path opens a new context window instead.
    #[serde(default, skip_serializing_if = "is_false")]
    pub lossy_context_compaction_enabled: bool,
    /// Whether successful tool output may be compacted in model-facing context.
    /// The complete output remains stored and recoverable through `history_read`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub tool_output_compression_enabled: bool,
    /// Vision delegate configuration for models without native vision support.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vision_delegate: Option<VisionDelegateConfig>,
    /// Model capability flags keyed by normalized model id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_capabilities: BTreeMap<String, ModelCapabilities>,
    /// Multi-provider routes keyed by normalized (trimmed, lowercased) model id.
    /// A model without routes keeps the active-provider-plus-backup behaviour.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_routes: BTreeMap<String, Vec<ModelRoute>>,
    /// How provider HTTP requests reach the network: off | system | custom.
    #[serde(default)]
    pub http_proxy_mode: HttpProxyMode,
    /// Proxy URL used when `http_proxy_mode` is `custom`, e.g. `http://127.0.0.1:10808`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_proxy_url: Option<String>,
    /// User-Agent sent on provider HTTP requests. Empty uses the built-in default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_user_agent: Option<String>,
    /// Whether the in-process local relay (for Codex / CC Switch) is running.
    #[serde(default, skip_serializing_if = "is_false")]
    pub local_relay_enabled: bool,
    /// Loopback port the local relay listens on (127.0.0.1 only).
    #[serde(default = "default_local_relay_port")]
    pub local_relay_port: u16,
    /// Bearer key callers must present to the local relay. Never log this value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_relay_api_key: Option<String>,
}

impl Default for UserConfig {
    fn default() -> Self {
        let provider = CloudProviderConfig {
            id: "default".to_owned(),
            name: "openai".to_owned(),
            base_url: default_base_url(),
            wire_api: ProviderWireApi::default(),
            trust_level: ProviderTrustLevel::Relay,
            api_key: None,
            api_keys: Vec::new(),
            note: None,
        };
        Self {
            locale: default_locale(),
            mode: Mode::default(),
            custom_instructions: None,
            personality: default_personality(),
            local_memory_enabled: false,
            tool_memory_enabled: default_tool_memory_enabled(),
            provider: default_provider(),
            model: String::new(),
            reasoning_effort: default_reasoning_effort(),
            reasoning_efforts: default_reasoning_efforts(),
            max_provider_retries: default_max_provider_retries(),
            provider_retry_rules: default_provider_retry_rules(),
            provider_interrupt_rules: default_provider_interrupt_rules(),
            provider_fallback_enabled: default_provider_fallback_enabled(),
            max_tool_rounds: default_max_tool_rounds(),
            circuit_failure_threshold: default_circuit_failure_threshold(),
            stream_first_event_timeout_secs: default_stream_first_event_timeout_secs(),
            stream_idle_timeout_secs: default_stream_idle_timeout_secs(),
            non_stream_timeout_secs: default_non_stream_timeout_secs(),
            model_call_log_retention_days: default_model_call_log_retention_days(),
            record_model_requests: false,
            circuit_recovery_success_threshold: default_circuit_recovery_success_threshold(),
            circuit_recovery_wait_secs: default_circuit_recovery_wait_secs(),
            circuit_error_rate_threshold_percent: default_circuit_error_rate_threshold_percent(),
            circuit_min_request_count: default_circuit_min_request_count(),
            base_url: provider.base_url.clone(),
            api_key: None,
            providers: vec![provider.clone()],
            active_provider_id: Some(provider.id),
            last_workspace_root: None,
            workspace_home: None,
            hidden_project_paths: Vec::new(),
            skip_local_api_confirmation: false,
            model_context_windows: BTreeMap::new(),
            context_compaction_threshold_percent: DEFAULT_CONTEXT_COMPACTION_THRESHOLD_PERCENT,
            lossy_context_compaction_enabled: false,
            tool_output_compression_enabled: false,
            vision_delegate: None,
            model_capabilities: BTreeMap::new(),
            model_routes: BTreeMap::new(),
            http_proxy_mode: HttpProxyMode::default(),
            http_proxy_url: None,
            http_user_agent: None,
            local_relay_enabled: false,
            local_relay_port: default_local_relay_port(),
            local_relay_api_key: None,
        }
    }
}

/// On-disk project under the workspace home.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ProjectDir {
    pub path: String,
    pub dir_name: String,
    pub title: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ProjectCleanupItem {
    pub relative_path: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ProjectDiskUsage {
    pub project: ProjectDir,
    pub total_bytes: u64,
    pub cleanable_bytes: u64,
    pub skipped_entries: u64,
    #[serde(default)]
    pub skipped_paths: Vec<String>,
    pub cleanable_items: Vec<ProjectCleanupItem>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ProjectDiskUsageReport {
    pub projects: Vec<ProjectDiskUsage>,
    pub total_bytes: u64,
    pub cleanable_bytes: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CleanupProjectParams {
    pub workspace_home: String,
    pub project_path: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CleanupProjectResult {
    pub removed_bytes: u64,
    pub removed_items: Vec<String>,
    pub failed_items: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CreateProjectParams {
    pub workspace_home: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CreateProjectResult {
    pub project: ProjectDir,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ImportProjectParams {
    pub workspace_home: String,
    pub source_path: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ImportProjectResult {
    pub project: ProjectDir,
    pub already_existed: bool,
    pub copied: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RenameProjectParams {
    pub path: String,
    pub title: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RenameProjectResult {
    pub project: ProjectDir,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct PingResult {
    pub ok: bool,
    pub version: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct CreateSessionParams {
    pub workspace_root: String,
    #[serde(default)]
    pub mode: Mode,
    #[serde(default = "default_provider")]
    pub provider: String,
    /// Model id for the session. Callers must supply it; there is no fallback default.
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct CreateSessionResult {
    pub session: Session,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct ListSessionsParams {
    #[serde(default)]
    pub workspace_root: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct ListSessionsResult {
    pub sessions: Vec<Session>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct GetSessionDetailParams {
    pub session_id: Uuid,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct GetSessionDetailResult {
    pub detail: SessionDetail,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct ReplaySessionParams {
    pub session_id: Uuid,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct ReplayStep {
    pub kind: String,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<ToolName>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub success: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct ReplaySessionResult {
    pub session: Session,
    pub events: Vec<PersistedSessionEvent>,
    pub steps: Vec<ReplayStep>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct GetConfigParams {
    pub workspace_root: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct GetConfigResult {
    pub config: WorkspaceConfig,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct SetConfigParams {
    pub workspace_root: String,
    pub mode: Mode,
    pub provider: String,
    pub model: String,
    /// When `Some`, rewrite `.xcoding/command-allowlist`. `None` leaves the file unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_allowlist: Option<Vec<String>>,
    /// When `Some`, rewrite `.xcoding/command-denylist`. `None` leaves the file unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_denylist: Option<Vec<String>>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct SetConfigResult {
    pub config: WorkspaceConfig,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ChatImageAttachment {
    /// MIME type, e.g. `image/png`.
    pub mime_type: String,
    /// Raw base64 payload without a `data:` prefix.
    pub data_base64: String,
    /// Optional original file name for display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FollowUpQueueStatus {
    Queued,
    NotStarted,
    Cancelled,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct FollowUpQueueTextFile {
    pub id: String,
    pub name: String,
    pub content: String,
    pub language: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct FollowUpQueueEntry {
    pub id: Uuid,
    pub session_id: Uuid,
    pub text: String,
    pub images: Vec<ChatImageAttachment>,
    pub text_files: Vec<FollowUpQueueTextFile>,
    pub status: FollowUpQueueStatus,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct QueueFollowUpParams {
    pub session_id: Uuid,
    pub text: String,
    #[serde(default)]
    pub images: Vec<ChatImageAttachment>,
    #[serde(default)]
    pub text_files: Vec<FollowUpQueueTextFile>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SetFollowUpQueueStatusParams {
    pub session_id: Uuid,
    pub follow_up_id: Uuid,
    pub status: FollowUpQueueStatus,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct DeleteFollowUpQueueEntryParams {
    pub session_id: Uuid,
    pub follow_up_id: Uuid,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct ChatParams {
    pub workspace_root: String,
    pub message: String,
    #[serde(default)]
    pub mode: Option<Mode>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    /// When set, continue an existing finished session instead of creating a new one.
    #[serde(default)]
    pub session_id: Option<Uuid>,
    /// Optional image attachments for vision-capable models.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<ChatImageAttachment>>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct ChatResult {
    pub session: Session,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<Message>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct RollbackRestorePointParams {
    pub session_id: Uuid,
    pub restore_point_id: Uuid,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct RollbackRestorePointResult {
    pub session: Session,
    pub restore_point: RestorePoint,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct CancelSessionParams {
    pub session_id: Uuid,
    /// Optional assistant text already shown in the UI; persisted on cancel/steer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partial_assistant: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct CancelSessionResult {
    pub session: Session,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct ResolveActionParams {
    pub session_id: Uuid,
    pub action_id: Uuid,
    pub approved: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct ResolveActionResult {
    pub session: Session,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<Message>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SessionEvent {
    TextDelta {
        session_id: Uuid,
        delta: String,
    },
    MessageCompleted {
        session_id: Uuid,
        message: Message,
    },
    /// Local memories that were provided to the model for this assistant reply.
    MemoryCitations {
        session_id: Uuid,
        message_id: Uuid,
        memories: Vec<MemoryCitation>,
    },
    Plan {
        session_id: Uuid,
        steps: Vec<PlanStep>,
    },
    ToolStart {
        session_id: Uuid,
        tool_call: ToolCall,
        summary: String,
    },
    ToolEnd {
        session_id: Uuid,
        tool_call: ToolCall,
        success: bool,
        summary: String,
    },
    /// A non-persisted snapshot of a running foreground command's output tail.
    ToolOutput {
        session_id: Uuid,
        tool_call_id: String,
        tail: String,
    },
    PatchPreview {
        session_id: Uuid,
        preview: PatchPreview,
    },
    ApprovalRequested {
        session_id: Uuid,
        action: PendingAction,
        summary: String,
    },
    RestorePointRolledBack {
        session_id: Uuid,
        restore_point: RestorePoint,
        summary: String,
    },
    SessionCancelled {
        session_id: Uuid,
        message: String,
    },
    TaskCompleted {
        session_id: Uuid,
        summary: TaskSummary,
    },
    /// A retryable cloud-provider interruption occurred before output was received.
    Retrying {
        session_id: Uuid,
        attempt: u32,
        max_attempts: u32,
        message: String,
    },
    /// The stream broke after text was already shown, and the turn is being
    /// restarted. Clients must discard the text streamed for the current
    /// assistant turn so the retried answer does not render twice.
    StreamReset {
        session_id: Uuid,
        discarded_chars: usize,
        reason: String,
    },
    /// Sanitized audit record for one model HTTP request. It deliberately excludes
    /// credentials, request messages, and generated text.
    ModelCall {
        session_id: Uuid,
        provider: String,
        /// Configured id of the provider that served this request. Empty for
        /// records written before provider identity was recorded.
        #[serde(default)]
        provider_id: String,
        /// Display name of the provider that served this request.
        #[serde(default)]
        provider_name: String,
        /// Stable configured credential id; never the credential value.
        #[serde(default)]
        key_id: String,
        /// Masked tail of the credential used, never the credential itself.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key_hint: Option<String>,
        /// Logical model selected for the session.
        model: String,
        /// Model identifier sent to the upstream endpoint. This differs from
        /// `model` when a provider route defines a model override.
        #[serde(default)]
        effective_model: String,
        endpoint: String,
        purpose: String,
        round: u32,
        attempt: u32,
        max_attempts: u32,
        success: bool,
        output_chars: usize,
        tool_calls: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        /// Model identifier returned by the upstream, when the wire protocol
        /// reported one. The request and response bodies are never persisted.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model_reported: Option<String>,
        /// Milliseconds from request start until the first proven stream event.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ttft_ms: Option<u64>,
        /// Total wall-clock milliseconds for the entire provider attempt.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total_ms: Option<u64>,
        /// Provider-reported input tokens for this request, when available.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt_tokens: Option<usize>,
    },
    /// Vision delegate started processing images.
    VisionDelegateStart {
        session_id: Uuid,
        image_count: usize,
        delegate_model: String,
        /// True when the images come from an earlier turn rather than the
        /// message the user just sent, so the UI can say so instead of
        /// implying the current message has attachments. Defaults to false so
        /// events persisted before this field stay readable.
        #[serde(default)]
        historical: bool,
    },
    /// Vision delegate successfully returned image descriptions.
    VisionDelegateSuccess {
        session_id: Uuid,
        image_count: usize,
        description_length: usize,
    },
    /// Vision delegate failed to process images.
    VisionDelegateFailed {
        session_id: Uuid,
        image_count: usize,
        error: String,
    },
    /// Image descriptions were substituted into one request. Reported once per
    /// turn so the size the descriptions add to the prompt is observable,
    /// including cache hits that produce no delegate call.
    VisionDescriptionsApplied {
        session_id: Uuid,
        image_count: usize,
        /// Characters spent on descriptions of attachments from earlier turns.
        historical_chars: usize,
        /// True when the historical budget was reached and at least one earlier
        /// description was clipped or omitted.
        truncated: bool,
        /// True when the event describes compact cards for images from earlier
        /// turns rather than the attachment the user just sent. Defaults to
        /// false so events persisted before this field stay readable.
        #[serde(default)]
        historical: bool,
    },
    /// The early history prefix represented by the saved compaction summary.
    ContextCompacted {
        session_id: Uuid,
        compacted_message_count: usize,
        summary: String,
    },
    Error {
        session_id: Uuid,
        message: String,
    },
}

fn default_provider() -> String {
    "openai".to_owned()
}

fn default_reasoning_effort() -> String {
    "high".to_owned()
}

fn default_reasoning_efforts() -> Vec<String> {
    vec![
        "none".to_owned(),
        "minimal".to_owned(),
        "low".to_owned(),
        "medium".to_owned(),
        "high".to_owned(),
        "xhigh".to_owned(),
        "max".to_owned(),
        "ultra".to_owned(),
    ]
}

fn default_max_provider_retries() -> u32 {
    DEFAULT_MAX_PROVIDER_RETRIES
}

fn default_provider_retry_rules() -> Vec<String> {
    DEFAULT_PROVIDER_RETRY_RULES
        .iter()
        .map(|rule| (*rule).to_owned())
        .collect()
}

fn default_provider_interrupt_rules() -> Vec<String> {
    DEFAULT_PROVIDER_INTERRUPT_RULES
        .iter()
        .map(|rule| (*rule).to_owned())
        .collect()
}

fn default_provider_fallback_enabled() -> bool {
    false
}

fn default_max_tool_rounds() -> u32 {
    DEFAULT_MAX_TOOL_ROUNDS
}

fn default_circuit_failure_threshold() -> u32 {
    DEFAULT_CIRCUIT_FAILURE_THRESHOLD
}

fn default_stream_first_event_timeout_secs() -> u64 {
    DEFAULT_STREAM_FIRST_EVENT_TIMEOUT_SECS
}

fn default_stream_idle_timeout_secs() -> u64 {
    DEFAULT_STREAM_IDLE_TIMEOUT_SECS
}

fn default_non_stream_timeout_secs() -> u64 {
    DEFAULT_NON_STREAM_TIMEOUT_SECS
}

fn default_model_call_log_retention_days() -> u32 {
    DEFAULT_MODEL_CALL_LOG_RETENTION_DAYS
}

fn default_circuit_recovery_success_threshold() -> u32 {
    DEFAULT_CIRCUIT_RECOVERY_SUCCESS_THRESHOLD
}

fn default_circuit_recovery_wait_secs() -> u64 {
    DEFAULT_CIRCUIT_RECOVERY_WAIT_SECS
}

fn default_circuit_error_rate_threshold_percent() -> u32 {
    DEFAULT_CIRCUIT_ERROR_RATE_THRESHOLD_PERCENT
}

fn default_circuit_min_request_count() -> u32 {
    DEFAULT_CIRCUIT_MIN_REQUEST_COUNT
}

fn default_base_url() -> String {
    "https://ai.v58.dev".to_owned()
}

fn default_locale() -> String {
    "en".to_owned()
}

fn default_personality() -> String {
    DEFAULT_PERSONALITY.to_owned()
}

fn default_tool_memory_enabled() -> bool {
    true
}

fn default_plan_step_status() -> PlanStepStatus {
    PlanStepStatus::Pending
}

fn default_context_compaction_threshold_percent() -> u32 {
    DEFAULT_CONTEXT_COMPACTION_THRESHOLD_PERCENT
}

fn default_local_relay_port() -> u16 {
    DEFAULT_LOCAL_RELAY_PORT
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn round_trips_json_rpc_request() {
        let request = JsonRpcRequest::new(json!(1), "system.ping", json!({}));
        let encoded = serde_json::to_string(&request).expect("request serializes");
        let decoded: JsonRpcRequest = serde_json::from_str(&encoded).expect("request parses");

        assert_eq!(decoded, request);
        assert!(decoded.is_valid_version());
    }

    #[test]
    fn defaults_plan_step_status_for_legacy_plan_events() {
        let step: PlanStep =
            serde_json::from_value(json!({ "id": "inspect", "description": "Inspect files" }))
                .expect("legacy plan step parses");
        assert_eq!(step.status, PlanStepStatus::Pending);

        let step: PlanStep = serde_json::from_value(
            json!({ "id": "step_1", "description": "Read code", "status": "in_progress" }),
        )
        .expect("plan step with status parses");
        assert_eq!(step.status, PlanStepStatus::InProgress);
        assert_eq!(step.status.as_str(), "in_progress");
    }

    #[test]
    fn maps_update_plan_tool_name() {
        let name: ToolName = serde_json::from_value(json!("update_plan")).expect("name parses");
        assert_eq!(name, ToolName::UpdatePlan);
        assert_eq!(name.as_str(), "update_plan");
    }

    #[test]
    fn maps_context_memory_tool_names() {
        for (encoded, expected) in [
            ("new_context", ToolName::NewContext),
            ("history_list", ToolName::HistoryList),
            ("history_read", ToolName::HistoryRead),
            ("history_search", ToolName::HistorySearch),
            ("notes_list", ToolName::NotesList),
            ("notes_read", ToolName::NotesRead),
            ("notes_search", ToolName::NotesSearch),
            ("notes_append", ToolName::NotesAppend),
            ("notes_write", ToolName::NotesWrite),
        ] {
            let name: ToolName =
                serde_json::from_value(json!(encoded)).expect("context tool name parses");
            assert_eq!(name, expected);
            assert_eq!(name.as_str(), encoded);
        }
    }

    #[test]
    fn serializes_context_window_boundaries() {
        let window = ContextWindow {
            session_id: Uuid::nil(),
            window_index: 1,
            start_message_count: 2,
            created_at: DateTime::parse_from_rfc3339("2026-09-10T00:00:00Z")
                .expect("timestamp parses")
                .with_timezone(&Utc),
        };
        let encoded = serde_json::to_value(&window).expect("context window serializes");
        assert_eq!(encoded["window_index"], 1);
        assert_eq!(encoded["start_message_count"], 2);
        let decoded: ContextWindow =
            serde_json::from_value(encoded).expect("context window round-trips");
        assert_eq!(decoded, window);
    }

    #[test]
    fn serializes_local_memory_notes() {
        let memory = LocalMemory {
            id: Uuid::nil(),
            workspace_root: "d:/work/demo".to_owned(),
            content: "keep this".to_owned(),
            created_at: DateTime::parse_from_rfc3339("2026-09-10T00:00:00Z")
                .expect("timestamp parses")
                .with_timezone(&Utc),
        };
        let encoded = serde_json::to_value(&memory).expect("local memory serializes");
        assert_eq!(encoded["content"], "keep this");
        let decoded: LocalMemory =
            serde_json::from_value(encoded).expect("local memory round-trips");
        assert_eq!(decoded, memory);
    }

    #[test]
    fn context_tool_page_and_note_limits_match_the_lossless_contract() {
        assert_eq!(MIN_CONTEXT_TOOL_LIMIT, 1);
        assert_eq!(MAX_CONTEXT_TOOL_LIMIT, 100);
        assert_eq!(MAX_LOCAL_MEMORY_CHARS, 600);
        assert!(MIN_CONTEXT_TOOL_LIMIT <= MAX_CONTEXT_TOOL_LIMIT);
    }

    #[test]
    fn defaults_user_config_reasoning_effort() {
        let config: UserConfig = serde_json::from_value(json!({
            "locale": "en",
            "mode": "ask",
            "provider": "openai",
            "model": "gpt-5.5",
            "base_url": "https://example.test/v1"
        }))
        .expect("user config parses");
        assert_eq!(config.reasoning_effort, "high");
        assert_eq!(config.reasoning_efforts, default_reasoning_efforts());
        assert_eq!(
            config.stream_idle_timeout_secs,
            DEFAULT_STREAM_IDLE_TIMEOUT_SECS
        );
        assert_eq!(config.max_provider_retries, DEFAULT_MAX_PROVIDER_RETRIES);
        assert_eq!(config.provider_retry_rules, default_provider_retry_rules());
        assert_eq!(
            config.provider_interrupt_rules,
            default_provider_interrupt_rules()
        );
        assert!(!config.provider_fallback_enabled);
        assert_eq!(config.max_tool_rounds, DEFAULT_MAX_TOOL_ROUNDS);
        assert_eq!(
            config.circuit_failure_threshold,
            DEFAULT_CIRCUIT_FAILURE_THRESHOLD
        );
        assert_eq!(
            config.stream_first_event_timeout_secs,
            DEFAULT_STREAM_FIRST_EVENT_TIMEOUT_SECS
        );
        assert_eq!(
            config.non_stream_timeout_secs,
            DEFAULT_NON_STREAM_TIMEOUT_SECS
        );
        assert_eq!(
            config.circuit_recovery_success_threshold,
            DEFAULT_CIRCUIT_RECOVERY_SUCCESS_THRESHOLD
        );
        assert_eq!(
            config.circuit_recovery_wait_secs,
            DEFAULT_CIRCUIT_RECOVERY_WAIT_SECS
        );
        assert_eq!(
            config.circuit_error_rate_threshold_percent,
            DEFAULT_CIRCUIT_ERROR_RATE_THRESHOLD_PERCENT
        );
        assert_eq!(
            config.circuit_min_request_count,
            DEFAULT_CIRCUIT_MIN_REQUEST_COUNT
        );
        assert!(config.providers.is_empty());
        assert_eq!(config.active_provider_id, None);
        assert!(!config.skip_local_api_confirmation);
    }

    #[test]
    fn user_config_preserves_empty_provider_rule_lists() {
        let mut config = UserConfig::default();
        config.provider_retry_rules.clear();
        config.provider_interrupt_rules.clear();

        let value = serde_json::to_value(&config).expect("user config serializes");
        let parsed: UserConfig = serde_json::from_value(value).expect("user config parses");

        assert!(parsed.provider_retry_rules.is_empty());
        assert!(parsed.provider_interrupt_rules.is_empty());
    }

    #[test]
    fn serializes_local_api_confirmation_only_when_enabled() {
        let default_config = UserConfig::default();
        let default_json =
            serde_json::to_value(&default_config).expect("default config serializes");
        assert!(default_json.get("skip_local_api_confirmation").is_none());

        let enabled = UserConfig {
            skip_local_api_confirmation: true,
            ..default_config
        };
        let enabled_json = serde_json::to_value(&enabled).expect("enabled config serializes");
        assert_eq!(enabled_json["skip_local_api_confirmation"], true);
    }

    #[test]
    fn defaults_and_round_trips_lossy_context_compaction_flag() {
        let default_config = UserConfig::default();
        assert!(!default_config.lossy_context_compaction_enabled);
        let default_json =
            serde_json::to_value(&default_config).expect("default config serializes");
        assert!(
            default_json
                .get("lossy_context_compaction_enabled")
                .is_none()
        );

        let enabled = UserConfig {
            lossy_context_compaction_enabled: true,
            ..default_config
        };
        let enabled_json = serde_json::to_value(&enabled).expect("enabled config serializes");
        assert_eq!(enabled_json["lossy_context_compaction_enabled"], true);
        let decoded: UserConfig =
            serde_json::from_value(enabled_json).expect("enabled config round-trips");
        assert!(decoded.lossy_context_compaction_enabled);

        let legacy: UserConfig = serde_json::from_value(json!({})).expect("legacy config parses");
        assert!(!legacy.lossy_context_compaction_enabled);
    }

    #[test]
    fn defaults_and_round_trips_tool_output_compression_flag() {
        let default_config = UserConfig::default();
        assert!(!default_config.tool_output_compression_enabled);
        let default_json =
            serde_json::to_value(&default_config).expect("default config serializes");
        assert!(
            default_json
                .get("tool_output_compression_enabled")
                .is_none()
        );

        let enabled = UserConfig {
            tool_output_compression_enabled: true,
            ..default_config
        };
        let enabled_json = serde_json::to_value(&enabled).expect("enabled config serializes");
        assert_eq!(enabled_json["tool_output_compression_enabled"], true);
        let decoded: UserConfig =
            serde_json::from_value(enabled_json).expect("enabled config round-trips");
        assert!(decoded.tool_output_compression_enabled);

        let legacy: UserConfig = serde_json::from_value(json!({})).expect("legacy config parses");
        assert!(!legacy.tool_output_compression_enabled);
    }

    #[test]
    fn defaults_and_round_trips_model_context_windows() {
        let legacy: UserConfig = serde_json::from_value(json!({
            "locale": "en",
            "mode": "ask",
            "provider": "openai",
            "model": "gpt-5.5",
            "base_url": "https://example.test/v1"
        }))
        .expect("legacy user config parses");
        assert!(legacy.model_context_windows.is_empty());
        assert!(
            serde_json::to_value(&legacy)
                .expect("legacy config serializes")
                .get("model_context_windows")
                .is_none()
        );

        let mut windows = BTreeMap::new();
        windows.insert("gpt-5.5".to_owned(), 272_000usize);
        let configured = UserConfig {
            model_context_windows: windows,
            ..UserConfig::default()
        };
        let json = serde_json::to_value(&configured).expect("configured config serializes");
        assert_eq!(json["model_context_windows"]["gpt-5.5"], 272_000);
        let decoded: UserConfig =
            serde_json::from_value(json).expect("configured config round-trips");
        assert_eq!(decoded.model_context_windows["gpt-5.5"], 272_000);
    }

    #[test]
    fn defaults_and_round_trips_model_call_log_retention_days() {
        let legacy: UserConfig = serde_json::from_value(json!({})).expect("legacy config parses");
        assert_eq!(legacy.model_call_log_retention_days, 30);
        assert_eq!(
            UserConfig::default().model_call_log_retention_days,
            DEFAULT_MODEL_CALL_LOG_RETENTION_DAYS
        );

        let configured = UserConfig {
            model_call_log_retention_days: 90,
            ..UserConfig::default()
        };
        let encoded = serde_json::to_value(&configured).expect("configured config serializes");
        assert_eq!(encoded["model_call_log_retention_days"], 90);
        let decoded: UserConfig =
            serde_json::from_value(encoded).expect("configured config round-trips");
        assert_eq!(decoded.model_call_log_retention_days, 90);
    }

    #[test]
    fn defaults_and_round_trips_http_user_agent() {
        let legacy: UserConfig = serde_json::from_value(json!({})).expect("legacy config parses");
        assert_eq!(legacy.http_user_agent, None);
        assert!(
            serde_json::to_value(&legacy)
                .expect("legacy config serializes")
                .get("http_user_agent")
                .is_none()
        );

        let configured = UserConfig {
            http_user_agent: Some("codex-cli/1.2.3".to_owned()),
            ..UserConfig::default()
        };
        let encoded = serde_json::to_value(&configured).expect("configured config serializes");
        assert_eq!(encoded["http_user_agent"], "codex-cli/1.2.3");
        let decoded: UserConfig =
            serde_json::from_value(encoded).expect("configured config round-trips");
        assert_eq!(decoded.http_user_agent.as_deref(), Some("codex-cli/1.2.3"));
    }

    #[test]
    fn defaults_and_round_trips_local_relay_settings() {
        let default_config = UserConfig::default();
        assert!(!default_config.local_relay_enabled);
        assert_eq!(default_config.local_relay_port, DEFAULT_LOCAL_RELAY_PORT);
        assert_eq!(default_config.local_relay_api_key, None);
        let default_json =
            serde_json::to_value(&default_config).expect("default config serializes");
        assert!(default_json.get("local_relay_enabled").is_none());
        assert!(default_json.get("local_relay_api_key").is_none());
        assert_eq!(default_json["local_relay_port"], DEFAULT_LOCAL_RELAY_PORT);

        let legacy: UserConfig = serde_json::from_value(json!({})).expect("legacy config parses");
        assert!(!legacy.local_relay_enabled);
        assert_eq!(legacy.local_relay_port, DEFAULT_LOCAL_RELAY_PORT);
        assert_eq!(legacy.local_relay_api_key, None);

        let configured = UserConfig {
            local_relay_enabled: true,
            local_relay_port: 19000,
            local_relay_api_key: Some("xcoding-local-test".to_owned()),
            ..UserConfig::default()
        };
        let json = serde_json::to_value(&configured).expect("configured config serializes");
        assert_eq!(json["local_relay_enabled"], true);
        assert_eq!(json["local_relay_port"], 19000);
        assert_eq!(json["local_relay_api_key"], "xcoding-local-test");
        let decoded: UserConfig =
            serde_json::from_value(json).expect("configured config round-trips");
        assert_eq!(decoded, configured);
    }

    #[test]
    fn default_user_config_has_no_model_routes() {
        let config = UserConfig::default();
        assert!(config.model_routes.is_empty());
        assert!(
            serde_json::to_value(&config)
                .expect("default config serializes")
                .get("model_routes")
                .is_none(),
            "an unrouted config must not grow a model_routes key on disk"
        );
    }

    #[test]
    fn defaults_and_round_trips_model_routes() {
        let configured = UserConfig {
            model_routes: BTreeMap::from([(
                "claude-opus-5-thinking".to_owned(),
                vec![
                    ModelRoute {
                        provider_id: "official".to_owned(),
                        weight: 5,
                        enabled: true,
                        model_override: None,
                    },
                    ModelRoute {
                        provider_id: "relay".to_owned(),
                        weight: 3,
                        enabled: true,
                        model_override: Some("claude-opus-5".to_owned()),
                    },
                ],
            )]),
            ..UserConfig::default()
        };
        let json = serde_json::to_value(&configured).expect("routed config serializes");
        assert_eq!(
            json["model_routes"]["claude-opus-5-thinking"][1]["model_override"],
            "claude-opus-5"
        );
        let decoded: UserConfig = serde_json::from_value(json).expect("routed config round-trips");
        assert_eq!(decoded.model_routes["claude-opus-5-thinking"].len(), 2);
        assert_eq!(decoded.model_routes["claude-opus-5-thinking"][0].weight, 5);
    }

    #[test]
    fn model_route_defaults_weight_and_enabled() {
        let route: ModelRoute = serde_json::from_value(json!({ "provider_id": "official" }))
            .expect("minimal model route parses");
        assert_eq!(route.weight, 1);
        assert!(route.enabled);
        assert!(route.model_override.is_none());
    }

    #[test]
    fn defaults_user_config_includes_provider_slot() {
        let config = UserConfig::default();
        assert_eq!(config.base_url, "https://ai.v58.dev");
        assert!(
            config.model.is_empty(),
            "user config must not carry a hardcoded fallback model"
        );
        assert_eq!(config.providers.len(), 1);
        assert_eq!(config.providers[0].base_url, "https://ai.v58.dev");
        assert_eq!(
            config.providers[0].wire_api,
            ProviderWireApi::ChatCompletions
        );
        assert_eq!(config.active_provider_id.as_deref(), Some("default"));
    }

    #[test]
    fn provider_wire_api_is_backward_compatible() {
        let legacy: CloudProviderConfig = serde_json::from_value(json!({
            "id": "legacy",
            "name": "Legacy provider",
            "base_url": "https://example.test"
        }))
        .expect("legacy provider config parses");
        assert_eq!(legacy.wire_api, ProviderWireApi::ChatCompletions);

        let responses = CloudProviderConfig {
            wire_api: ProviderWireApi::Responses,
            ..legacy
        };
        let encoded = serde_json::to_value(responses).expect("provider config serializes");
        assert_eq!(encoded["wire_api"], "responses");

        let anthropic: ProviderWireApi = serde_json::from_value(json!("anthropic_messages"))
            .expect("Anthropic Messages protocol parses");
        assert_eq!(anthropic, ProviderWireApi::AnthropicMessages);
        assert_eq!(
            serde_json::to_value(anthropic).expect("Anthropic protocol serializes"),
            "anthropic_messages"
        );
    }

    #[test]
    fn provider_api_key_defaults_priority_to_one() {
        let key: ProviderApiKey = serde_json::from_value(json!({
            "id": "key-a",
            "key": "sk-test"
        }))
        .expect("provider key parses");
        assert_eq!(key.weight, 1);
        assert_eq!(key.priority, 1);
    }

    #[test]
    fn defaults_session_params() {
        let params: CreateSessionParams = serde_json::from_value(json!({
            "workspace_root": "D:/work/demo"
        }))
        .expect("params parse");

        assert_eq!(params.mode, Mode::Ask);
        assert_eq!(
            serde_json::to_value(Mode::FullAuto).unwrap(),
            serde_json::json!("full-auto")
        );
        assert_eq!(
            serde_json::from_value::<Mode>(serde_json::json!("full-auto")).unwrap(),
            Mode::FullAuto
        );
        assert_eq!(params.provider, "openai");
        assert!(
            params.model.is_empty(),
            "session params must not fall back to a hardcoded model"
        );
    }

    #[test]
    fn serializes_session_event_notification() {
        let session_id = Uuid::nil();
        let notification = JsonRpcNotification::new(
            "session.event",
            SessionEvent::TextDelta {
                session_id,
                delta: "Hello".to_owned(),
            },
        );

        assert_eq!(
            serde_json::to_value(notification).expect("notification serializes"),
            json!({
                "jsonrpc": "2.0",
                "method": "session.event",
                "params": {
                    "type": "text_delta",
                    "session_id": session_id,
                    "delta": "Hello"
                }
            })
        );
    }

    #[test]
    fn serializes_tool_output_event() {
        let session_id = Uuid::nil();
        let notification = JsonRpcNotification::new(
            "session.event",
            SessionEvent::ToolOutput {
                session_id,
                tool_call_id: "call-1".to_owned(),
                tail: "progress 1\n".to_owned(),
            },
        );

        assert_eq!(
            serde_json::to_value(notification).expect("notification serializes"),
            json!({
                "jsonrpc": "2.0",
                "method": "session.event",
                "params": {
                    "type": "tool_output",
                    "session_id": session_id,
                    "tool_call_id": "call-1",
                    "tail": "progress 1\n"
                }
            })
        );
    }

    #[test]
    fn serializes_memory_citation_events() {
        let session_id = Uuid::nil();
        let message_id = Uuid::from_u128(1);
        let event = SessionEvent::MemoryCitations {
            session_id,
            message_id,
            memories: vec![MemoryCitation {
                id: Uuid::from_u128(2),
                content: "Use the release checklist.".to_owned(),
                created_at: DateTime::parse_from_rfc3339("2026-07-27T00:00:00Z")
                    .unwrap()
                    .with_timezone(&Utc),
            }],
        };

        let value = serde_json::to_value(event).expect("memory citations serialize");
        assert_eq!(value["type"], "memory_citations");
        assert_eq!(value["session_id"], session_id.to_string());
        assert_eq!(value["message_id"], message_id.to_string());
        assert_eq!(value["memories"][0]["content"], "Use the release checklist.");
    }

    #[test]
    fn serializes_read_only_tool_events() {
        let event = SessionEvent::ToolStart {
            session_id: Uuid::nil(),
            tool_call: ToolCall {
                id: "call_1".to_owned(),
                name: ToolName::ReadFile,
                arguments: json!({ "path": "src/main.rs" }),
            },
            summary: "Read src/main.rs".to_owned(),
        };

        assert_eq!(
            serde_json::to_value(event).expect("event serializes"),
            json!({
                "type": "tool_start",
                "session_id": "00000000-0000-0000-0000-000000000000",
                "tool_call": {
                    "id": "call_1",
                    "name": "read_file",
                    "arguments": { "path": "src/main.rs" }
                },
                "summary": "Read src/main.rs"
            })
        );
    }
}
