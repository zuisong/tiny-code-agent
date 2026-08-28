use std::sync::Arc;

use futures::future::BoxFuture;
use serde::Deserialize;
use tokio::process::Command;

use tca_agent_core::types::{AbortSignal, AgentTool, AgentToolResult, AgentToolUpdateCallback, ToolResultContent};

use crate::error::AgentError;
use crate::state::HarnessState as AgentState;
use crate::permissions::{PermissionPolicy, ToolPermission};
use crate::tools::truncate::{format_size, truncate_tail, DEFAULT_MAX_BYTES, DEFAULT_MAX_LINES};

#[derive(Debug, Deserialize)]
pub struct BashArgs {
    /// Bash command to execute
    pub command: String,
    /// Timeout in seconds (optional, no default timeout)
    pub timeout: Option<f64>,
}

const MAX_TIMEOUT_SECONDS: f64 = 2_147_483_647.0 / 1000.0;

pub fn create_bash_tool(state: Arc<AgentState>, policy: Option<Arc<PermissionPolicy>>) -> AgentTool {
    AgentTool {
        name: "bash".into(),
        label: "bash".into(),
        description: format!("Execute a bash command in the current working directory. Returns stdout and stderr. Output is truncated to last {} lines or {}KB (whichever is hit first). If truncated, full output is saved to a temp file. Optionally provide a timeout in seconds.", DEFAULT_MAX_LINES, DEFAULT_MAX_BYTES / 1024),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "command": { "type": "string", "description": "Shell command to execute" },
                "timeout": { "type": "integer", "description": "Timeout in seconds (optional)" }
            },
            "required": ["command"]
        }),
        execution_mode: None,
        executionMode: None,
        prepare_arguments: None,
        prepareArguments: None,
        execute: Arc::new(move |id: String, args: serde_json::Value, signal: Option<AbortSignal>, _on_update: Option<AgentToolUpdateCallback>| {
            let state = Arc::clone(&state);
            let policy = policy.clone();
            Box::pin(async move {
                let parsed: BashArgs = serde_json::from_value(args).map_err(|e| anyhow::anyhow!(AgentError::Message(format!("invalid args: {e}"))))?;
                // permission check
                if let Some(pol) = &policy {
                    match pol.check_command(&parsed.command) {
                        ToolPermission::Denied(reason) => return Ok(create_error_result(format!("Blocked by policy: {reason}"), id)),
                        ToolPermission::Ask(reason) => {
                            let prompt = format!("bash `{}` — {reason} — allow?", parsed.command);
                            let allow = tokio::task::spawn_blocking({
                                let prompt = prompt.clone();
                                move || tca_agent_core::confirm::confirm_blocking(&prompt)
                            }).await.unwrap_or(false);
                            if !allow {
                                return Ok(create_error_result(format!("Denied by user: {}", parsed.command), id));
                            }
                        }
                        ToolPermission::Allowed => {}
                    }
                    match pol.check_tool("bash") {
                        ToolPermission::Denied(reason) => return Ok(create_error_result(format!("Blocked by policy: {reason}"), id)),
                        ToolPermission::Ask(reason) => {
                            let prompt = format!("tool `bash` — {reason} — allow? {}", parsed.command);
                            let allow = tokio::task::spawn_blocking({
                                let prompt = prompt.clone();
                                move || tca_agent_core::confirm::confirm_blocking(&prompt)
                            }).await.unwrap_or(false);
                            if !allow {
                                return Ok(create_error_result(format!("Denied by user: bash"), id));
                            }
                        }
                        ToolPermission::Allowed => {}
                    }
                }
                if let Some(t) = parsed.timeout {
                    if !t.is_finite() || t <= 0.0 {
                        return Ok(create_error_result(format!("Invalid timeout: must be finite >0, got {t}"), id));
                    }
                    if t > MAX_TIMEOUT_SECONDS {
                        return Ok(create_error_result(format!("Invalid timeout: maximum is {MAX_TIMEOUT_SECONDS} seconds"), id));
                    }
                }
                if signal.as_ref().map(|s| s.is_aborted()).unwrap_or(false) {
                    anyhow::bail!("aborted");
                }
                let output = run_bash(&state, &parsed.command, parsed.timeout).await.unwrap_or_else(|e| format!("Error: {e}"));
                Ok(AgentToolResult {
                    content: vec![ToolResultContent::Text { text: output }],
                    details: serde_json::Value::String(id),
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

fn create_error_result(msg: String, _id: String) -> AgentToolResult {
    AgentToolResult {
        content: vec![ToolResultContent::Text { text: msg }],
        details: serde_json::Value::Null,
        usage: None,
        added_tool_names: None,
        addedToolNames: None,
        terminate: None,
        is_error: Some(true),
        isError: Some(true),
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

    let truncation = truncate_tail(&combined, DEFAULT_MAX_LINES, DEFAULT_MAX_BYTES);
    let mut output_text = if truncation.truncated { truncation.content.clone() } else { combined.clone() };
    if truncation.truncated {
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
    }
    if output_text.is_empty() {
        output_text = "(no output)".to_string();
    }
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
