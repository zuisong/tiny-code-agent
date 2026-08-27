use std::sync::Arc;
use tca_agent_core::types::{AgentTool, AgentToolResult, ToolResultContent};
use futures::future::BoxFuture;

pub struct ToolRegistry {
    tools: Vec<AgentTool>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self { tools: Vec::new() }
    }

    pub fn register(&mut self, tool: AgentTool) {
        self.tools.push(tool);
    }

    pub fn all(&self) -> &[AgentTool] {
        &self.tools
    }
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Build toolset for harness — stub version, real implementation would wire file/bash/search etc.
pub fn build_toolset() -> Vec<AgentTool> {
    vec![
        AgentTool {
            name: "bash".into(),
            label: "bash".into(),
            description: "Execute bash command".into(),
            parameters: serde_json::json!({"type": "object", "properties": {"command": {"type": "string"}}}),
            execution_mode: None,
            executionMode: None,
            prepare_arguments: None,
            prepareArguments: None,
            execute: Arc::new(|_id: String, _args: serde_json::Value, _signal: Option<tca_agent_core::types::AbortSignal>, _on_update: Option<tca_agent_core::types::AgentToolUpdateCallback>| {
                Box::pin(async move {
                    Ok(AgentToolResult {
                        content: vec![ToolResultContent::Text { text: "stub bash: not implemented".into() }],
                        details: serde_json::Value::Null,
                        usage: None,
                        added_tool_names: None,
                        addedToolNames: None,
                        terminate: None,
                        is_error: Some(false),
                        isError: Some(false),
                    })
                }) as BoxFuture<'static, anyhow::Result<AgentToolResult>>
            }),
        },
        AgentTool {
            name: "read_file".into(),
            label: "read_file".into(),
            description: "Read file".into(),
            parameters: serde_json::json!({"type": "object", "properties": {"path": {"type": "string"}}}),
            execution_mode: None,
            executionMode: None,
            prepare_arguments: None,
            prepareArguments: None,
            execute: Arc::new(|_id: String, _args: serde_json::Value, _signal: Option<tca_agent_core::types::AbortSignal>, _on_update: Option<tca_agent_core::types::AgentToolUpdateCallback>| {
                Box::pin(async move {
                    Ok(AgentToolResult {
                        content: vec![ToolResultContent::Text { text: "stub read_file".into() }],
                        details: serde_json::Value::Null,
                        usage: None,
                        added_tool_names: None,
                        addedToolNames: None,
                        terminate: None,
                        is_error: Some(false),
                        isError: Some(false),
                    })
                }) as BoxFuture<'static, anyhow::Result<AgentToolResult>>
            }),
        },
    ]
}

/// Compatibility overload that matches original builder signature
pub fn build_toolset_with_state(
    _state: Arc<std::path::PathBuf>,
    _skills: Arc<crate::skills::SkillRegistry>,
    _policy: Arc<crate::permissions::PermissionPolicy>,
) -> Vec<AgentTool> {
    build_toolset()
}
