//! Bash tool for executing shell commands
//!
//! Provides safe shell command execution with output truncation.

use std::sync::Arc;

use schemars::JsonSchema;
use tokio::process::Command;

use crate::{
    agent::{confirm::confirm_blocking, permissions::{PermissionPolicy, ToolPermission}},
    AgentError, AgentState, json_schema_for, truncate_chars,
};

#[derive(Clone)]
pub struct BashTool {
    state: Arc<AgentState>,
    policy: Option<Arc<PermissionPolicy>>,
}

impl BashTool {
    /// Create a new BashTool (policy-less — sequential default like pi fallback)
    pub fn new(state: Arc<AgentState>) -> Self {
        Self { state, policy: None }
    }

    /// Create with permission policy — enables dialoguer confirm for Ask mode (pi plan/ask)
    pub fn with_policy(state: Arc<AgentState>, policy: Arc<PermissionPolicy>) -> Self {
        Self { state, policy: Some(policy) }
    }
}

use rig::tool::Tool;
use serde::Deserialize;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct BashArgs {
    /// A shell command to run in the workspace.
    command: String,
}

impl Tool for BashTool {
    const NAME: &'static str = "bash";
    type Error = AgentError;
    type Args = BashArgs;
    type Output = String;

    fn description(&self) -> String {
        "Run a shell command inside the current workspace. Use this to inspect files, run tests, format code, and perform coding work. Destructive or privileged commands are blocked.".to_string()
    }

    fn parameters(&self) -> serde_json::Value {
        json_schema_for::<BashArgs>()
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        // pi beforeToolCall: permission check + dialoguer confirm for Ask
        if let Some(policy) = &self.policy {
            match policy.check_command(&args.command) {
                ToolPermission::Denied(reason) => {
                    return Err(AgentError::Message(format!("Blocked by policy: {reason}")));
                }
                ToolPermission::Ask(reason) => {
                    let prompt = format!("bash `{}` — {reason} — allow?", args.command);
                    let allow = tokio::task::spawn_blocking(move || confirm_blocking(&prompt))
                        .await
                        .unwrap_or(false);
                    if !allow {
                        return Err(AgentError::Message(format!("Denied by user: {}", args.command)));
                    }
                }
                ToolPermission::Allowed => {}
            }
        }
        run_bash(self.state.as_ref(), &args.command).await
    }
}

/// Run a bash command with safety checks
async fn run_bash(state: &AgentState, command: &str) -> Result<String, AgentError> {
    check_safety(command)?;

    let output = Command::new(&state.shell_path)
        .args(["-c", command])
        .current_dir(&state.workdir)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .await
        .map_err(|e| AgentError::Message(format!("Command execution failed: {e}")))?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    let combined = if stdout.is_empty() {
        stderr
    } else if stderr.is_empty() {
        stdout
    } else {
        format!("{stdout}\n{stderr}")
    };

    Ok(truncate_chars(&combined, state.max_output_bytes))
}

/// Safety check for dangerous commands
fn check_safety(command: &str) -> Result<(), AgentError> {
    let blocked = [
        "rm -rf /",
        "rm -rf /*",
        "mkfs",
        "dd if=/dev/zero",
        ":(){:|:&};:",
        "sudo rm",
        "su -",
    ];

    let lower = command.to_lowercase();
    for pattern in blocked {
        if lower.contains(pattern) {
            return Err(AgentError::Message(format!(
                "Blocked potentially destructive command containing: {pattern}"
            )));
        }
    }

    Ok(())
}
