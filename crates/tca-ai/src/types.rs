#![allow(non_snake_case, dead_code, clippy::all)]
// Ported from packages/agent/src/types.ts — keep 1:1 with pi, do not redesign.
// Covers the full surface used by agent-loop.ts (and agent.ts) so a diff stays readable.
// pi-ai primitives (TextContent etc.) are re-declared here to avoid a separate crate.

use std::collections::HashSet;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// AbortSignal — pi passes DOM AbortSignal; Rust port uses cooperative flag
// ---------------------------------------------------------------------------

/// Cooperative cancellation token — `signal?.aborted` in pi maps to `is_aborted()`.
#[derive(Debug, Clone, Default)]
pub struct AbortSignal {
    inner: Arc<AtomicBool>,
}
impl AbortSignal {
    pub fn new() -> Self {
        Self { inner: Arc::new(AtomicBool::new(false)) }
    }
    pub fn abort(&self) {
        self.inner.store(true, Ordering::SeqCst);
    }
    pub fn is_aborted(&self) -> bool {
        self.inner.load(Ordering::SeqCst)
    }
    /// Alias for TS `signal.aborted`
    pub fn aborted(&self) -> bool {
        self.is_aborted()
    }
}

// ---------------------------------------------------------------------------
// pi-ai primitives (packages/ai/src/types.ts subset)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TextContent {
    #[serde(rename = "type")]
    pub content_type: String, // "text"
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_signature: Option<String>,
}
impl TextContent {
    pub fn new(text: impl Into<String>) -> Self {
        Self { content_type: "text".into(), text: text.into(), text_signature: None }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ThinkingContent {
    #[serde(rename = "type")]
    pub content_type: String, // "thinking"
    pub thinking: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking_signature: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub redacted: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImageContent {
    #[serde(rename = "type")]
    pub content_type: String, // "image"
    pub data: String,
    pub mime_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UsageCost {
    pub input: f64,
    pub output: f64,
    #[serde(rename = "cacheRead")]
    pub cache_read: f64,
    #[serde(rename = "cacheWrite")]
    pub cache_write: f64,
    pub total: f64,
}
impl Default for UsageCost {
    fn default() -> Self {
        Self { input: 0.0, output: 0.0, cache_read: 0.0, cache_write: 0.0, total: 0.0 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    #[serde(default)]
    pub cache_read: u64,
    #[serde(default)]
    pub cache_write: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_write_1h: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<u64>,
    pub total_tokens: u64,
    pub cost: UsageCost,
}
impl Default for Usage {
    fn default() -> Self {
        Self {
            input: 0,
            output: 0,
            cache_read: 0,
            cache_write: 0,
            cache_write_1h: None,
            reasoning: None,
            total_tokens: 0,
            cost: UsageCost::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum StopReason {
    #[serde(rename = "pending")]
    Pending,
    #[serde(rename = "stop")]
    Stop,
    #[serde(rename = "length")]
    Length,
    #[serde(rename = "toolUse")]
    ToolUse,
    #[serde(rename = "toolCalls")]
    ToolCalls, // alias used in some providers
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "aborted")]
    Aborted,
    #[serde(rename = "deferred")]
    Deferred,
}

/// pi-ai `Model<Api>` — minimal fields needed by the loop.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub api: String,
    pub provider: String,
    #[serde(default, rename = "baseUrl")]
    pub base_url: String,
    #[serde(default)]
    pub reasoning: bool,
    #[serde(default)]
    pub context_window: u64,
    #[serde(default, rename = "maxTokens")]
    pub max_tokens: u64,
}
impl Default for Model {
    fn default() -> Self {
        Self {
            id: "unknown".into(),
            name: "unknown".into(),
            api: "unknown".into(),
            provider: "unknown".into(),
            base_url: String::new(),
            reasoning: false,
            context_window: 0,
            max_tokens: 0,
        }
    }
}

/// Tool definition as seen by the provider (`pi-ai Tool`)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmTool {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value, // JSON Schema (TypeBox TSchema serialized)
}

/// Context passed to `Models.streamSimple` — mirrors `pi-ai Context`
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmContext {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system_prompt: Option<String>,
    pub messages: Vec<Message>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<LlmTool>>,
}

// --- Message sub-types (pi-ai Message) ---

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserMessage {
    pub role: String, // "user"
    pub content: UserMessageContent,
    pub timestamp: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum UserMessageContent {
    Text(String),
    Blocks(Vec<UserContentBlock>),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum UserContentBlock {
    #[serde(rename = "text")]
    Text { text: String },
    #[serde(rename = "image")]
    Image { data: String, mimeType: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantMessage {
    pub role: String, // "assistant"
    pub content: Vec<AssistantContent>,
    pub api: String,
    pub provider: String,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_id: Option<String>,
    #[serde(default)]
    pub usage: Usage,
    pub stop_reason: StopReason,
    #[serde(rename = "stopReason")]
    pub stopReason: StopReason,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_stop_reason: Option<String>,
    pub timestamp: u64,
}

/// Content block inside `AssistantMessage::content`
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum AssistantContent {
    #[serde(rename = "text")]
    Text { text: String, #[serde(skip_serializing_if = "Option::is_none")] textSignature: Option<String> },
    #[serde(rename = "thinking")]
    Thinking { thinking: String, #[serde(skip_serializing_if = "Option::is_none")] thinkingSignature: Option<String>, #[serde(skip_serializing_if = "Option::is_none")] redacted: Option<bool> },
    #[serde(rename = "toolCall")]
    ToolCall(AgentToolCall),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolResultMessage {
    pub role: String, // "toolResult"
    pub tool_call_id: String,
    #[serde(rename = "toolCallId")]
    pub toolCallId: String, // alias for TS compat — keep both serialized
    pub tool_name: String,
    #[serde(rename = "toolName")]
    pub toolName: String,
    pub content: Vec<ToolResultContent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added_tool_names: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "addedToolNames")]
    pub addedToolNames: Option<Vec<String>>,
    pub is_error: bool,
    #[serde(rename = "isError")]
    pub isError: bool,
    pub timestamp: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ToolResultContent {
    #[serde(rename = "text")]
    Text { text: String },
    #[serde(rename = "image")]
    Image { data: String, mimeType: String },
}

/// Union of all LLM messages — `pi-ai Message`
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "role")]
pub enum Message {
    #[serde(rename = "user")]
    User(UserMessage),
    #[serde(rename = "assistant")]
    Assistant(AssistantMessage),
    #[serde(rename = "toolResult")]
    ToolResult(ToolResultMessage),
}

// Event protocol for streaming assistant responses
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AssistantMessageEvent {
    #[serde(rename = "start")]
    Start { partial: AssistantMessage },
    #[serde(rename = "text_start")]
    TextStart { contentIndex: usize, partial: AssistantMessage },
    #[serde(rename = "text_delta")]
    TextDelta { contentIndex: usize, delta: String, partial: AssistantMessage },
    #[serde(rename = "text_end")]
    TextEnd { contentIndex: usize, content: String, partial: AssistantMessage },
    #[serde(rename = "thinking_start")]
    ThinkingStart { contentIndex: usize, partial: AssistantMessage },
    #[serde(rename = "thinking_delta")]
    ThinkingDelta { contentIndex: usize, delta: String, partial: AssistantMessage },
    #[serde(rename = "thinking_end")]
    ThinkingEnd { contentIndex: usize, content: String, partial: AssistantMessage },
    #[serde(rename = "toolcall_start")]
    ToolcallStart { contentIndex: usize, partial: AssistantMessage },
    #[serde(rename = "toolcall_delta")]
    ToolcallDelta { contentIndex: usize, delta: String, partial: AssistantMessage },
    #[serde(rename = "toolcall_end")]
    ToolcallEnd { contentIndex: usize, toolCall: AgentToolCall, partial: AssistantMessage },
    #[serde(rename = "done")]
    Done { reason: String, message: AssistantMessage },
    #[serde(rename = "error")]
    Error { message: AssistantMessage },
}

// ---------------------------------------------------------------------------
// Agent-level types (packages/agent/src/types.ts)
// ---------------------------------------------------------------------------
// StreamFn and AssistantMessageEventStream live in `crate::agent::stream`
// (see stream.rs) to avoid a circular dependency — they are re-exported
// from pi_types for 1:1 discoverability.
// We keep the type alias here as a thin wrapper so `pi_types::StreamFn`
// remains the canonical import site if stream.rs is not used directly.

/// Options passed to `StreamFn` — mirrors `pi-ai SimpleStreamOptions`
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SimpleStreamOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apiKey: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maxTokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toolChoice: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<ThinkingLevel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking_level: Option<ThinkingLevel>,
}

/// Sequential vs parallel tool batch execution — `pi ToolExecutionMode`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolExecutionMode {
    Sequential,
    Parallel,
}
impl Default for ToolExecutionMode {
    fn default() -> Self {
        Self::Parallel
    }
}

/// Controls queued message draining — `pi QueueMode`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QueueMode {
    #[serde(rename = "all")]
    All,
    #[serde(rename = "one-at-a-time")]
    OneAtATime,
}
impl Default for QueueMode {
    fn default() -> Self {
        Self::All
    }
}

/// Mirrors `AgentToolCall = Extract<AssistantMessage["content"][number], {type:"toolCall"}>`
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentToolCall {
    #[serde(rename = "type", default = "default_toolcall_type")]
    pub content_type: String, // "toolCall"
    pub id: String,
    pub name: String,
    pub arguments: serde_json::Value, // Record<string, any> — validated against tool schema
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thought_signature: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thoughtSignature: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
}
fn default_toolcall_type() -> String {
    "toolCall".into()
}

/// Result returned from `beforeToolCall` — `pi BeforeToolCallResult`
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BeforeToolCallResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminate: Option<bool>,
}

/// Partial override returned from `afterToolCall` — `pi AfterToolCallResult`
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AfterToolCallResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<Vec<ToolResultContent>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "isError")]
    pub isError: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminate: Option<bool>,
}

/// Context passed to `beforeToolCall` — `pi BeforeToolCallContext`
#[derive(Debug, Clone)]
pub struct BeforeToolCallContext {
    pub assistant_message: AssistantMessage,
    pub assistantMessage: AssistantMessage, // TS alias
    pub tool_call: AgentToolCall,
    pub toolCall: AgentToolCall,
    pub args: serde_json::Value,
    pub context: AgentContext,
}

/// Context passed to `afterToolCall` — `pi AfterToolCallContext`
#[derive(Debug, Clone)]
pub struct AfterToolCallContext {
    pub assistant_message: AssistantMessage,
    pub assistantMessage: AssistantMessage,
    pub tool_call: AgentToolCall,
    pub toolCall: AgentToolCall,
    pub args: serde_json::Value,
    pub result: AgentToolResult,
    pub is_error: bool,
    pub isError: bool,
    pub context: AgentContext,
}

/// Context passed to `shouldStopAfterTurn` — `pi ShouldStopAfterTurnContext`
#[derive(Debug, Clone)]
pub struct ShouldStopAfterTurnContext {
    pub message: AssistantMessage,
    pub tool_results: Vec<ToolResultMessage>,
    pub toolResults: Vec<ToolResultMessage>,
    pub context: AgentContext,
    pub new_messages: Vec<AgentMessage>,
    pub newMessages: Vec<AgentMessage>,
}

/// Replacement runtime state before next provider request — `pi AgentLoopTurnUpdate`
#[derive(Debug, Clone, Default)]
pub struct AgentLoopTurnUpdate {
    pub context: Option<AgentContext>,
    pub model: Option<Model>,
    pub thinking_level: Option<ThinkingLevel>,
    pub thinkingLevel: Option<ThinkingLevel>,
}

pub type PrepareNextTurnContext = ShouldStopAfterTurnContext;

/// Thinking/reasoning level for models that support it — `pi ThinkingLevel`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThinkingLevel {
    Off,
    Minimal,
    Low,
    Medium,
    High,
    XHigh,
    Max,
}
impl Default for ThinkingLevel {
    fn default() -> Self {
        Self::Off
    }
}
impl std::fmt::Display for ThinkingLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            Self::Off => "off",
            Self::Minimal => "minimal",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
            Self::Max => "max",
        };
        f.write_str(s)
    }
}

/// AgentMessage union — `pi AgentMessage = Message | CustomAgentMessages[key]`
/// Custom messages are preserved as raw JSON so unknown roles round-trip.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AgentMessage {
    User(UserMessage),
    Assistant(AssistantMessage),
    ToolResult(ToolResultMessage),
    System(SystemMessage),
    Custom(serde_json::Value),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemMessage {
    pub role: String, // "system"
    pub content: String,
    #[serde(default)]
    pub timestamp: u64,
}

impl AgentMessage {
    pub fn role(&self) -> &str {
        match self {
            Self::User(_) => "user",
            Self::Assistant(_) => "assistant",
            Self::ToolResult(_) => "toolResult",
            Self::System(_) => "system",
            Self::Custom(v) => v.get("role").and_then(|r| r.as_str()).unwrap_or("custom"),
        }
    }
}

/// Public agent state — `pi AgentState`
#[derive(Debug, Clone)]
pub struct AgentState {
    pub system_prompt: String,
    pub systemPrompt: String,
    pub model: Model,
    pub thinking_level: ThinkingLevel,
    pub thinkingLevel: ThinkingLevel,
    pub tools: Vec<AgentTool>,
    pub messages: Vec<AgentMessage>,
    pub is_streaming: bool,
    pub isStreaming: bool,
    pub streaming_message: Option<AgentMessage>,
    pub streamingMessage: Option<AgentMessage>,
    pub pending_tool_calls: HashSet<String>,
    pub pendingToolCalls: HashSet<String>,
    pub error_message: Option<String>,
    pub errorMessage: Option<String>,
}
impl Default for AgentState {
    fn default() -> Self {
        Self {
            system_prompt: String::new(),
            systemPrompt: String::new(),
            model: Model::default(),
            thinking_level: ThinkingLevel::Off,
            thinkingLevel: ThinkingLevel::Off,
            tools: Vec::new(),
            messages: Vec::new(),
            is_streaming: false,
            isStreaming: false,
            streaming_message: None,
            streamingMessage: None,
            pending_tool_calls: HashSet::new(),
            pendingToolCalls: HashSet::new(),
            error_message: None,
            errorMessage: None,
        }
    }
}

/// Final or partial result produced by a tool — `pi AgentToolResult<T>`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentToolResult {
    pub content: Vec<ToolResultContent>,
    pub details: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added_tool_names: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "addedToolNames")]
    pub addedToolNames: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminate: Option<bool>,
    // NOTE: `isError` is NOT part of AgentToolResult in pi; it is tracked
    // alongside the result (see FinalizedToolCallOutcome). Kept here as
    // optional compat for callers that previously set it inline.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "isError")]
    pub isError: Option<bool>,
}
impl Default for AgentToolResult {
    fn default() -> Self {
        Self {
            content: Vec::new(),
            details: serde_json::Value::Object(Default::default()),
            usage: None,
            added_tool_names: None,
            addedToolNames: None,
            terminate: None,
            is_error: None,
            isError: None,
        }
    }
}
impl AgentToolResult {
    /// Helper mirroring `createErrorToolResult` in agent-loop.ts
    pub fn error(text: impl Into<String>) -> Self {
        Self {
            content: vec![ToolResultContent::Text { text: text.into() }],
            details: serde_json::Value::Object(Default::default()),
            ..Default::default()
        }
    }
    pub fn text(text: impl Into<String>, details: serde_json::Value) -> Self {
        Self {
            content: vec![ToolResultContent::Text { text: text.into() }],
            details,
            ..Default::default()
        }
    }
}

/// Callback used by tools to stream partial execution updates — `pi AgentToolUpdateCallback`
pub type AgentToolUpdateCallback =
    Arc<dyn Fn(AgentToolResult) + Send + Sync>;

/// Tool definition used by the agent runtime — `pi AgentTool`
pub struct AgentTool {
    pub name: String,
    pub label: String,
    pub description: String,
    pub parameters: serde_json::Value, // TSchema JSON Schema
    pub execution_mode: Option<ToolExecutionMode>,
    pub executionMode: Option<ToolExecutionMode>,
    /// Optional compatibility shim for raw arguments before validation
    pub prepare_arguments: Option<Arc<dyn Fn(serde_json::Value) -> serde_json::Value + Send + Sync>>,
    pub prepareArguments: Option<Arc<dyn Fn(serde_json::Value) -> serde_json::Value + Send + Sync>>,
    pub execute: Arc<
        dyn Fn(
                String,
                serde_json::Value,
                Option<AbortSignal>,
                Option<AgentToolUpdateCallback>,
            ) -> BoxFuture<'static, anyhow::Result<AgentToolResult>>
            + Send
            + Sync,
    >,
}
impl std::fmt::Debug for AgentTool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentTool")
            .field("name", &self.name)
            .field("label", &self.label)
            .field("description", &self.description)
            .field("execution_mode", &self.execution_mode)
            .finish_non_exhaustive()
    }
}
// Safety: AgentTool is cloneable by cloning its Arcs
impl Clone for AgentTool {
    fn clone(&self) -> Self {
        Self {
            name: self.name.clone(),
            label: self.label.clone(),
            description: self.description.clone(),
            parameters: self.parameters.clone(),
            execution_mode: self.execution_mode,
            executionMode: self.executionMode,
            prepare_arguments: self.prepare_arguments.clone(),
            prepareArguments: self.prepareArguments.clone(),
            execute: Arc::clone(&self.execute),
        }
    }
}

/// Context snapshot passed into the low-level agent loop — `pi AgentContext`
#[derive(Debug, Clone, Default)]
pub struct AgentContext {
    pub system_prompt: String,
    pub systemPrompt: String,
    pub messages: Vec<AgentMessage>,
    pub tools: Vec<AgentTool>,
}

// ---------------------------------------------------------------------------
// AgentLoopConfig — mirrors `pi AgentLoopConfig extends SimpleStreamOptions`
// ---------------------------------------------------------------------------

pub struct AgentLoopConfig {
    // SimpleStreamOptions (flattened)
    pub model: Model,
    pub api_key: Option<String>,
    pub apiKey: Option<String>,
    pub reasoning: Option<ThinkingLevel>,
    pub max_tokens: Option<u64>,
    pub maxTokens: Option<u64>,
    pub temperature: Option<f64>,
    pub tool_choice: Option<String>,
    pub toolChoice: Option<String>,

    // AgentLoopConfig own fields
    pub tool_execution: Option<ToolExecutionMode>,
    pub toolExecution: Option<ToolExecutionMode>,

    pub convert_to_llm: Arc<dyn Fn(Vec<AgentMessage>) -> BoxFuture<'static, Vec<Message>> + Send + Sync>,
    pub convertToLlm: Arc<dyn Fn(Vec<AgentMessage>) -> BoxFuture<'static, Vec<Message>> + Send + Sync>,

    pub transform_context:
        Option<Arc<dyn Fn(Vec<AgentMessage>, Option<AbortSignal>) -> BoxFuture<'static, Vec<AgentMessage>> + Send + Sync>>,
    pub transformContext:
        Option<Arc<dyn Fn(Vec<AgentMessage>, Option<AbortSignal>) -> BoxFuture<'static, Vec<AgentMessage>> + Send + Sync>>,

    pub get_api_key: Option<Arc<dyn Fn(String) -> BoxFuture<'static, Option<String>> + Send + Sync>>,
    pub getApiKey: Option<Arc<dyn Fn(String) -> BoxFuture<'static, Option<String>> + Send + Sync>>,

    pub should_stop_after_turn:
        Option<Arc<dyn Fn(ShouldStopAfterTurnContext, Option<AbortSignal>) -> BoxFuture<'static, bool> + Send + Sync>>,
    pub shouldStopAfterTurn:
        Option<Arc<dyn Fn(ShouldStopAfterTurnContext, Option<AbortSignal>) -> BoxFuture<'static, bool> + Send + Sync>>,

    pub prepare_next_turn:
        Option<Arc<dyn Fn(PrepareNextTurnContext, Option<AbortSignal>) -> BoxFuture<'static, Option<AgentLoopTurnUpdate>> + Send + Sync>>,
    pub prepareNextTurn:
        Option<Arc<dyn Fn(PrepareNextTurnContext, Option<AbortSignal>) -> BoxFuture<'static, Option<AgentLoopTurnUpdate>> + Send + Sync>>,

    pub get_steering_messages: Option<Arc<dyn Fn() -> BoxFuture<'static, Vec<AgentMessage>> + Send + Sync>>,
    pub getSteeringMessages: Option<Arc<dyn Fn() -> BoxFuture<'static, Vec<AgentMessage>> + Send + Sync>>,

    pub get_follow_up_messages: Option<Arc<dyn Fn() -> BoxFuture<'static, Vec<AgentMessage>> + Send + Sync>>,
    pub getFollowUpMessages: Option<Arc<dyn Fn() -> BoxFuture<'static, Vec<AgentMessage>> + Send + Sync>>,

    pub before_tool_call:
        Option<Arc<dyn Fn(BeforeToolCallContext, Option<AbortSignal>) -> BoxFuture<'static, Option<BeforeToolCallResult>> + Send + Sync>>,
    pub beforeToolCall:
        Option<Arc<dyn Fn(BeforeToolCallContext, Option<AbortSignal>) -> BoxFuture<'static, Option<BeforeToolCallResult>> + Send + Sync>>,

    pub after_tool_call:
        Option<Arc<dyn Fn(AfterToolCallContext, Option<AbortSignal>) -> BoxFuture<'static, Option<AfterToolCallResult>> + Send + Sync>>,
    pub afterToolCall:
        Option<Arc<dyn Fn(AfterToolCallContext, Option<AbortSignal>) -> BoxFuture<'static, Option<AfterToolCallResult>> + Send + Sync>>,
}
impl std::fmt::Debug for AgentLoopConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentLoopConfig")
            .field("model", &self.model)
            .field("tool_execution", &self.tool_execution)
            .finish_non_exhaustive()
    }
}
impl Default for AgentLoopConfig {
    fn default() -> Self {
        let noop_convert: Arc<dyn Fn(Vec<AgentMessage>) -> BoxFuture<'static, Vec<Message>> + Send + Sync> =
            Arc::new(|msgs: Vec<AgentMessage>| {
                Box::pin(async move {
                    msgs.into_iter()
                        .filter_map(|m| match m {
                            AgentMessage::User(u) => Some(Message::User(u)),
                            AgentMessage::Assistant(a) => Some(Message::Assistant(a)),
                            AgentMessage::ToolResult(t) => Some(Message::ToolResult(t)),
                            _ => None,
                        })
                        .collect()
                })
            });
        Self {
            model: Model::default(),
            api_key: None,
            apiKey: None,
            reasoning: None,
            max_tokens: None,
            maxTokens: None,
            temperature: None,
            tool_choice: None,
            toolChoice: None,
            tool_execution: None,
            toolExecution: None,
            convert_to_llm: Arc::clone(&noop_convert),
            convertToLlm: noop_convert,
            transform_context: None,
            transformContext: None,
            get_api_key: None,
            getApiKey: None,
            should_stop_after_turn: None,
            shouldStopAfterTurn: None,
            prepare_next_turn: None,
            prepareNextTurn: None,
            get_steering_messages: None,
            getSteeringMessages: None,
            get_follow_up_messages: None,
            getFollowUpMessages: None,
            before_tool_call: None,
            beforeToolCall: None,
            after_tool_call: None,
            afterToolCall: None,
        }
    }
}

// ---------------------------------------------------------------------------
// Events emitted by the Agent for UI updates — `pi AgentEvent`
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    #[serde(rename = "agent_start")]
    AgentStart,
    #[serde(rename = "agent_end")]
    AgentEnd { messages: Vec<AgentMessage> },
    #[serde(rename = "turn_start")]
    TurnStart,
    #[serde(rename = "turn_end")]
    TurnEnd { message: AgentMessage, toolResults: Vec<ToolResultMessage>, tool_results: Vec<ToolResultMessage> },
    #[serde(rename = "message_start")]
    MessageStart { message: AgentMessage },
    #[serde(rename = "message_update")]
    MessageUpdate { message: AgentMessage, assistantMessageEvent: AssistantMessageEvent, assistant_message_event: AssistantMessageEvent },
    #[serde(rename = "message_end")]
    MessageEnd { message: AgentMessage },
    #[serde(rename = "tool_execution_start")]
    ToolExecutionStart { toolCallId: String, tool_call_id: String, toolName: String, tool_name: String, args: serde_json::Value },
    #[serde(rename = "tool_execution_update")]
    ToolExecutionUpdate { toolCallId: String, tool_call_id: String, toolName: String, tool_name: String, args: serde_json::Value, partialResult: AgentToolResult, partial_result: AgentToolResult },
    #[serde(rename = "tool_execution_end")]
    ToolExecutionEnd { toolCallId: String, tool_call_id: String, toolName: String, tool_name: String, result: AgentToolResult, isError: bool, is_error: bool },
}

// Backwards-compat aliases
pub use AgentToolCall as ToolCall;
pub use ToolExecutionMode as AgentToolExecutionMode;
