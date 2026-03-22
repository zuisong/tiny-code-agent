//! Bash tool for executing shell commands
//!
//! Provides safe shell command execution with output truncation.

use std::sync::Arc;

use tokio::process::Command;

use crate::{AgentError, AgentState, truncate_chars};

#[derive(Clone)]
pub struct BashTool {
    state: Arc<AgentState>,
}

impl BashTool {
    /// Create a new BashTool
    pub fn new(state: Arc<AgentState>) -> Self {
        Self { state }
    }
}

use rig::tool::Tool;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct BashArgs {
    command: String,
}

impl Tool for BashTool {
    const NAME: &'static str = "bash";
    type Error = AgentError;
    type Args = BashArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> rig::completion::ToolDefinition {
        serde_json::from_value(serde_json::json!({
            "name": Self::NAME,
            "description": "Run a shell command inside the current workspace. Use this to inspect files, run tests, format code, and perform coding work. Destructive or privileged commands are blocked.",
            "parameters": {
                "type": "object",
                "properties": {
                    "command": {
                        "type": "string",
                        "description": "A shell command to run in the workspace."
                    }
                },
                "required": ["command"]
            }
        }))
        .expect("valid tool definition")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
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
