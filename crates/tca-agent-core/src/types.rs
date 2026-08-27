#![allow(non_snake_case)]
// Agent types — re-exports pi-ai primitives from tca-ai and adds agent-specific extensions
// Ported from src/agent/pi_types.rs agent section

pub use tca_ai::types::*;

use std::sync::Arc;
use futures::future::BoxFuture;

/// Trait to decouple harness hook without circular dependency
/// Mirrors pi's AgentLoop HarnessHook injected from harness crate
pub trait HarnessHook: Send + Sync {
    fn before_run(&self, ctx: &AgentContext) {}
    fn after_run(&self, ctx: &AgentContext) {}
}

/// Validate tool arguments stub — corresponds to packages/agent/src/proxy.ts validate_tool_arguments
pub struct AgentProxy;
impl AgentProxy {
    pub fn validate_tool_arguments(
        _tool: &AgentTool,
        _args: &serde_json::Value,
    ) -> anyhow::Result<()> {
        Ok(())
    }
}
