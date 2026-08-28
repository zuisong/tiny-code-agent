use std::sync::Arc;

use futures::future::BoxFuture;
use serde::Deserialize;

use tca_agent_core::types::{AbortSignal, AgentTool, AgentToolResult, AgentToolUpdateCallback, ToolResultContent};

use crate::error::AgentError;
use crate::skills::SkillRegistry;

#[derive(Debug, Deserialize)]
pub struct LoadSkillArgs {
    pub name: String,
}

pub fn create_load_skill_tool(skills: Arc<SkillRegistry>) -> AgentTool {
    AgentTool {
        name: "load_skill".into(),
        label: "load_skill".into(),
        description: "Load a skill by name to get its full instructions on demand.".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": { "name": { "type": "string", "description": "Skill name" } },
            "required": ["name"]
        }),
        execution_mode: None,
        executionMode: None,
        prepare_arguments: None,
        prepareArguments: None,
        execute: Arc::new(move |_id: String, args: serde_json::Value, _signal: Option<AbortSignal>, _on_update: Option<AgentToolUpdateCallback>| {
            let skills = Arc::clone(&skills);
            Box::pin(async move {
                let parsed: LoadSkillArgs = serde_json::from_value(args).map_err(|e| anyhow::anyhow!(AgentError::Message(format!("invalid args: {e}"))))?;
                let skill = skills.all().iter().find(|s| s.name == parsed.name);
                let out = if let Some(s) = skill {
                    format!("<skill name=\"{}\">\n{}\n</skill>", s.name, s.content)
                } else {
                    let available = skills.all().iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ");
                    return Ok(AgentToolResult {
                        content: vec![ToolResultContent::Text { text: format!("unknown skill '{}'. available: {}", parsed.name, available) }],
                        details: serde_json::Value::Null,
                        usage: None,
                        added_tool_names: None,
                        addedToolNames: None,
                        terminate: None,
                        is_error: Some(true),
                        isError: Some(true),
                    });
                };
                Ok(AgentToolResult {
                    content: vec![ToolResultContent::Text { text: out }],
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
    }
}
