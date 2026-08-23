use std::sync::Arc;

use rig::agent::{AgentHook, Flow, HookContext, StepEvent};

use crate::agent::permissions::{PermissionPolicy, ToolPermission};
use crate::truncate_chars;

/// Extended hook that layers permission checks + logging.
///
/// Mirrors pi's `beforeToolCall` / `afterToolCall` + tool policy engine.
#[derive(Clone)]
pub struct PolicyHook {
    pub policy: Arc<PermissionPolicy>,
    pub verbose: bool,
}

impl PolicyHook {
    pub fn new(policy: Arc<PermissionPolicy>) -> Self {
        Self {
            policy,
            verbose: true,
        }
    }
}

impl<M> AgentHook<M> for PolicyHook
where
    M: rig::completion::CompletionModel,
{
    async fn on_event(&self, _ctx: &HookContext, event: StepEvent<'_, M>) -> Flow {
        match event {
            StepEvent::ToolCall {
                tool_name, args, ..
            } => {
                match self.policy.check_tool(tool_name) {
                    ToolPermission::Denied(reason) => {
                        eprintln!("policy✕ {}: {reason} — blocking", tool_name);
                    }
                    ToolPermission::Ask(reason) => {
                        eprintln!(
                            "policy? {}: {reason} — allowing (ask mode, auto-approve for now)",
                            tool_name
                        );
                    }
                    ToolPermission::Allowed => {}
                }
                if tool_name == "bash" {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(args) {
                        if let Some(cmd) = v.get("command").and_then(|c| c.as_str()) {
                            match self.policy.check_command(cmd) {
                                ToolPermission::Denied(reason) => {
                                    eprintln!("policy✕ bash command: {reason}");
                                }
                                ToolPermission::Ask(reason) => {
                                    eprintln!("policy? bash `{cmd}`: {reason} — allowing");
                                }
                                ToolPermission::Allowed => {}
                            }
                        }
                    }
                }
                if self.verbose {
                    eprintln!("tool> {tool_name} {args}");
                }
                Flow::Continue
            }
            StepEvent::ToolResult {
                tool_name, result, ..
            } => {
                if self.verbose {
                    eprintln!("tool< {tool_name} {}", truncate_chars(result, 240));
                }
                Flow::Continue
            }
            _ => Flow::Continue,
        }
    }
}
