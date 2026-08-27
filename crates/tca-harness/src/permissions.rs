pub use tca_agent_core::permissions::{PermissionMode, PermissionPolicy, ToolPermission};

use tca_agent_core::types::{BeforeToolCallContext, BeforeToolCallResult};

/// Policy hook implementing before-tool-call check
pub struct PolicyHook {
    policy: std::sync::Arc<PermissionPolicy>,
}

impl PolicyHook {
    pub fn new(policy: std::sync::Arc<PermissionPolicy>) -> Self {
        Self { policy }
    }

    pub fn on_tool_call(&self, ctx: &BeforeToolCallContext) -> Option<BeforeToolCallResult> {
        // Simplified: check tool name against deny list
        if self.policy.deny_tools.contains(&ctx.tool_call.name) {
            return Some(BeforeToolCallResult {
                block: Some(true),
                reason: Some("Blocked by policy".into()),
                ..Default::default()
            });
        }
        None
    }
}
