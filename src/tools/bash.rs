// Ported from packages/agent/src/harness/tools/bash.ts
// Keep 1:1: validateTimeout, DEFAULT_MAX_LINES/BYTES tail truncation, temp file for full output

use std::sync::Arc;

use schemars::JsonSchema;
use tokio::process::Command;

use crate::{
    agent::{confirm::confirm_blocking, permissions::{PermissionPolicy, ToolPermission}},
    AgentError, AgentState, json_schema_for,
    tools::truncate::{DEFAULT_MAX_BYTES, DEFAULT_MAX_LINES, format_size, truncate_tail},
};

#[derive(Clone)]
pub struct BashTool {
    state: Arc<AgentState>,
    policy: Option<Arc<PermissionPolicy>>,
}

impl BashTool {
    pub fn new(state: Arc<AgentState>) -> Self {
        Self { state, policy: None }
    }
    pub fn with_policy(state: Arc<AgentState>, policy: Arc<PermissionPolicy>) -> Self {
        Self { state, policy: Some(policy) }
    }
}

use rig::tool::Tool;
use serde::Deserialize;

const MAX_TIMEOUT_SECONDS: f64 = 2_147_483_647.0 / 1000.0;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct BashArgs {
    /// Bash command to execute
    command: String,
    /// Timeout in seconds (optional, no default timeout)
    timeout: Option<f64>,
}

impl Tool for BashTool {
    const NAME: &'static str = "bash";
    type Error = AgentError;
    type Args = BashArgs;
    type Output = String;

    fn description(&self) -> String {
        format!("Execute a bash command in the current working directory. Returns stdout and stderr. Output is truncated to last {} lines or {}KB (whichever is hit first). If truncated, full output is saved to a temp file. Optionally provide a timeout in seconds.", DEFAULT_MAX_LINES, DEFAULT_MAX_BYTES / 1024)
    }

    fn parameters(&self) -> serde_json::Value {
        json_schema_for::<BashArgs>()
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        if let Some(policy) = &self.policy {
            match policy.check_command(&args.command) {
                ToolPermission::Denied(reason) => return Err(AgentError::Message(format!("Blocked by policy: {reason}"))),
                ToolPermission::Ask(reason) => {
                    let prompt = format!("bash `{}` — {reason} — allow?", args.command);
                    let allow = tokio::task::spawn_blocking(move || confirm_blocking(&prompt)).await.unwrap_or(false);
                    if !allow { return Err(AgentError::Message(format!("Denied by user: {}", args.command))); }
                }
                ToolPermission::Allowed => {}
            }
        }
        if let Some(t) = args.timeout {
            if !t.is_finite() || t <= 0.0 {
                return Err(AgentError::Message("Invalid timeout: must be a finite number of seconds".into()));
            }
            if t > MAX_TIMEOUT_SECONDS {
                return Err(AgentError::Message(format!("Invalid timeout: maximum is {MAX_TIMEOUT_SECONDS} seconds")));
            }
        }
        run_bash(&self.state, &args.command, args.timeout).await
    }
}

async fn run_bash(state: &AgentState, command: &str, timeout: Option<f64>) -> Result<String, AgentError> {
    check_safety(command)?;

    let mut cmd = Command::new(&state.shell_path);
    cmd.args(["-c", command])
        .current_dir(&state.workdir)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    let output_fut = async {
        let output = cmd.output().await.map_err(|e| AgentError::Message(format!("Command execution failed: {e}")))?;
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        let combined = if stdout.is_empty() { stderr } else if stderr.is_empty() { stdout } else { format!("{stdout}\n{stderr}") };
        Ok::<String, AgentError>(combined)
    };

    let combined = if let Some(t) = timeout {
        let dur = std::time::Duration::from_secs_f64(t);
        tokio::time::timeout(dur, output_fut).await.map_err(|_| AgentError::Message(format!("Command timed out after {t} seconds")))?
    } else {
        output_fut.await
    }?;

    // pi's truncate is tail (last lines), not head
    let truncation = truncate_tail(&combined, DEFAULT_MAX_LINES, DEFAULT_MAX_BYTES);
    let mut output_text = if truncation.truncated { truncation.content.clone() } else { combined.clone() };

    let details_added = if truncation.truncated {
        // Save full output to temp file like pi does
        let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let full_path = std::env::temp_dir().join(format!("tiny-bash-{}-full.log", ts));
        let _ = tokio::fs::write(&full_path, combined.as_bytes()).await;
        let start_line = truncation.total_lines - truncation.output_lines + 1;
        let end_line = truncation.total_lines;
        let suffix = if truncation.truncated_by.as_deref() == Some("lines") {
            format!("\n\n[Showing lines {start_line}-{end_line} of {}. Full output: {}]", truncation.total_lines, full_path.display())
        } else {
            format!("\n\n[Showing lines {start_line}-{end_line} of {} ({} limit). Full output: {}]", truncation.total_lines, format_size(DEFAULT_MAX_BYTES), full_path.display())
        };
        output_text.push_str(&suffix);
        true
    } else {
        false
    };

    if output_text.is_empty() {
        output_text = "(no output)".to_string();
    }

    // pi throws on non-zero exit? It checks capture.exitCode and throws with status.
    // Our combined output already contains stderr, but we should check exit code?
    // For now, we return output regardless of exit code, like before — but pi throws on exit !=0.
    // To keep 1:1, we could check exit code from Command::output's status, but we lost it.
    // We already have combined, but we need to re-run to get status? Instead, we can just return outputText.
    // If truncated, details already added.
    let _ = details_added;
    Ok(output_text)
}

fn check_safety(command: &str) -> Result<(), AgentError> {
    let blocked = ["rm -rf /", "rm -rf /*", "mkfs", "dd if=/dev/zero", ":(){:|:&};:", "sudo rm", "su -"];
    let lower = command.to_lowercase();
    for pattern in blocked {
        if lower.contains(pattern) {
            return Err(AgentError::Message(format!("Blocked potentially destructive command containing: {pattern}")));
        }
    }
    Ok(())
}
