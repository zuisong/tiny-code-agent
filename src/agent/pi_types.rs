// Ported from packages/agent/src/types.ts — keep 1:1 with pi, do not redesign.
// Only the subset required by agent-loop.ts is included.

use serde::{Deserialize, Serialize};

/// Sequential vs parallel tool batch execution — `pi ToolExecutionMode`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolExecutionMode {
    Sequential,
    Parallel,
}
impl Default for ToolExecutionMode {
    fn default() -> Self { Self::Parallel }
}

/// Controls queued message draining — `pi QueueMode`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueMode { All, OneAtATime }

/// Mirrors `AgentToolCall = Extract<AssistantMessage["content"][number], {type:"toolCall"}>`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentToolCall {
    pub id: String,
    pub name: String,
    pub arguments: serde_json::Value,
}

/// Result from `beforeToolCall`
#[derive(Debug, Clone)]
pub struct BeforeToolCallResult {
    pub block: bool,
    pub reason: Option<String>,
    pub terminate: Option<bool>,
}

/// Context for `beforeToolCall`
#[derive(Debug, Clone)]
pub struct BeforeToolCallContext {
    pub assistant_message: AgentMessage,
    pub tool_call: AgentToolCall,
    pub args: serde_json::Value,
    // context snapshot omitted for brevity — pi passes AgentContext
}

/// Tool result for the loop (`AgentToolResult`)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentToolResult {
    pub content: Vec<serde_json::Value>, // TextContent | ImageContent simplified as JSON
    pub details: serde_json::Value,
    pub is_error: bool,
    pub terminate: Option<bool>,
}

/// Minimal `AssistantMessage` mirroring pi-ai `AssistantMessage`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssistantMessage {
    pub role: String, // "assistant"
    pub content: Vec<AssistantContent>,
    #[serde(rename = "stopReason")]
    pub stop_reason: Option<String>, // "toolCalls" | "stop" | "length" | "error" | "aborted"
    #[serde(rename = "stopReason")]
    pub stopReason: Option<String>, // alias for TS compat
}

/// Content block inside AssistantMessage
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum AssistantContent {
    #[serde(rename = "text")]
    Text { text: String },
    #[serde(rename = "toolCall")]
    ToolCall(AgentToolCall),
}

/// Minimal `ToolResultMessage` — user role with tool_result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolResultMessage {
    pub role: String, // "toolResult" or "user" with tool_result
    pub tool_call_id: String,
    pub tool_name: String,
    pub result: AgentToolResult,
}

/// AgentMessage union — pi allows custom messages, we keep LLM subset
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "role")]
pub enum AgentMessage {
    #[serde(rename = "user")]
    User { content: String },
    #[serde(rename = "assistant")]
    Assistant(AssistantMessage),
    #[serde(rename = "toolResult")]
    ToolResult(ToolResultMessage),
    #[serde(rename = "system")]
    System { content: String },
}

/// AgentTool definition — mirrors `AgentTool` in types.ts
pub struct AgentTool {
    pub name: String,
    pub label: String,
    pub description: String,
    pub parameters: serde_json::Value,
    pub execution_mode: Option<ToolExecutionMode>,
    pub execute: Box<dyn Fn(String, serde_json::Value) -> futures::future::BoxFuture<'static, Result<AgentToolResult, anyhow::Error>> + Send + Sync>,
}

/// AgentContext snapshot — `systemPrompt + messages + tools`
pub struct AgentContext {
    pub system_prompt: String,
    pub messages: Vec<AgentMessage>,
    pub tools: Vec<AgentTool>,
}

/// Config for the loop — mirrors `AgentLoopConfig`
pub struct AgentLoopConfig {
    pub model: String,
    pub system_prompt: String,
    pub tool_execution: ToolExecutionMode,
    pub max_tokens: Option<u64>,
    pub before_tool_call: Option<Box<dyn Fn(BeforeToolCallContext) -> futures::future::BoxFuture<'static, Option<BeforeToolCallResult>> + Send + Sync>>,
    pub after_tool_call: Option<Box<dyn Fn(AgentToolCall, AgentToolResult) -> futures::future::BoxFuture<'static, Option<AgentToolResult>> + Send + Sync>>,
    pub should_stop_after_turn: Option<Box<dyn Fn(&AssistantMessage, &[ToolResultMessage]) -> futures::future::BoxFuture<'static, bool> + Send + Sync>>,
}
