#![allow(dead_code)]

use anyhow::Result;
use serde_json::Value;

use crate::types::AgentTool;

/// Validate tool arguments — stub for proxy.ts
pub fn validate_tool_arguments(_tool: &AgentTool, _args: &Value) -> Result<()> {
    Ok(())
}

pub struct AgentProxy;

impl AgentProxy {
    pub fn validate(&self, tool: &AgentTool, args: &Value) -> Result<()> {
        validate_tool_arguments(tool, args)
    }
}
