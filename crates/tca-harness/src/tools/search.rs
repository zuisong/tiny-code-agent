use std::sync::Arc;

use futures::future::BoxFuture;
use serde::Deserialize;

use tca_agent_core::types::{AbortSignal, AgentTool, AgentToolResult, AgentToolUpdateCallback, ToolResultContent};

use crate::error::AgentError;
use crate::state::HarnessState as AgentState;
use crate::utils::safe_path;

#[derive(Debug, Deserialize)]
pub struct ListFilesArgs {
    pub path: Option<String>,
    pub recursive: Option<bool>,
}

pub fn create_list_tool(state: Arc<AgentState>) -> AgentTool {
    AgentTool {
        name: "list_files".into(),
        label: "list_files".into(),
        description: "List files and directories in the workspace. Can list recursively.".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Directory to list" },
                "recursive": { "type": "boolean", "description": "Whether to list recursively" }
            }
        }),
        execution_mode: None,
        executionMode: None,
        prepare_arguments: None,
        prepareArguments: None,
        execute: Arc::new(move |_id: String, args: serde_json::Value, _signal: Option<AbortSignal>, _on_update: Option<AgentToolUpdateCallback>| {
            let state = Arc::clone(&state);
            Box::pin(async move {
                let parsed: ListFilesArgs = serde_json::from_value(args).map_err(|e| anyhow::anyhow!(AgentError::Message(format!("invalid args: {e}"))))?;
                let out = do_list(&state, parsed).await.map_err(|e| anyhow::anyhow!(e))?;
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

async fn do_list(state: &AgentState, args: ListFilesArgs) -> Result<String, AgentError> {
    let path_str = args.path.unwrap_or(".".to_string());
    let base_path = safe_path(&state.workdir, &path_str)?;
    let recursive = args.recursive.unwrap_or(false);
    if recursive {
        list_recursive(&base_path)
    } else {
        list_directory(&base_path)
    }
}

fn list_directory(base: &std::path::Path) -> Result<String, AgentError> {
    let entries = std::fs::read_dir(base).map_err(|e| AgentError::Message(format!("list failed for {}: {e}", base.display())))?;
    let mut names: Vec<String> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| AgentError::Message(format!("dir entry error: {e}")))?;
        let name = entry.file_name().to_string_lossy().to_string();
        let meta = entry.metadata().map_err(|e| AgentError::Message(format!("metadata error: {e}")))?;
        if meta.is_dir() {
            names.push(format!("{name}/"));
        } else {
            names.push(name);
        }
    }
    names.sort();
    if names.is_empty() {
        Ok("(empty directory)".into())
    } else {
        Ok(names.join("\n"))
    }
}

fn list_recursive(base: &std::path::Path) -> Result<String, AgentError> {
    let mut out = Vec::new();
    visit_recursive(base, base, &mut out)?;
    if out.is_empty() {
        Ok("(empty)".into())
    } else {
        out.sort();
        Ok(out.join("\n"))
    }
}

fn visit_recursive(root: &std::path::Path, current: &std::path::Path, out: &mut Vec<String>) -> Result<(), AgentError> {
    let entries = std::fs::read_dir(current).map_err(|e| AgentError::Message(format!("list failed: {e}")))?;
    for entry in entries {
        let entry = entry.map_err(|e| AgentError::Message(format!("dir error: {e}")))?;
        let path = entry.path();
        let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().to_string();
        let meta = entry.metadata().map_err(|e| AgentError::Message(format!("meta error: {e}")))?;
        if meta.is_dir() {
            out.push(format!("{rel}/"));
            visit_recursive(root, &path, out)?;
        } else {
            out.push(rel);
        }
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct SearchFilesArgs {
    pub pattern: String,
    pub path: Option<String>,
    pub recursive: Option<bool>,
}

pub fn create_search_tool(state: Arc<AgentState>) -> AgentTool {
    AgentTool {
        name: "search_files".into(),
        label: "search_files".into(),
        description: "Search for a pattern in files within the workspace.".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "pattern": { "type": "string", "description": "Pattern to search for" },
                "path": { "type": "string", "description": "Directory to search" },
                "recursive": { "type": "boolean", "description": "Whether to search recursively" }
            },
            "required": ["pattern"]
        }),
        execution_mode: None,
        executionMode: None,
        prepare_arguments: None,
        prepareArguments: None,
        execute: Arc::new(move |_id: String, args: serde_json::Value, _signal: Option<AbortSignal>, _on_update: Option<AgentToolUpdateCallback>| {
            let state = Arc::clone(&state);
            Box::pin(async move {
                let parsed: SearchFilesArgs = serde_json::from_value(args).map_err(|e| anyhow::anyhow!(AgentError::Message(format!("invalid args: {e}"))))?;
                let out = do_search(&state, parsed).await.map_err(|e| anyhow::anyhow!(e))?;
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

async fn do_search(state: &AgentState, args: SearchFilesArgs) -> Result<String, AgentError> {
    let path_str = args.path.unwrap_or(".".to_string());
    let base_path = safe_path(&state.workdir, &path_str)?;
    let recursive = args.recursive.unwrap_or(false);
    let pattern = args.pattern;
    let mut matches = Vec::new();
    if recursive {
        search_recursive(&base_path, &pattern, &mut matches)?;
    } else {
        search_dir(&base_path, &pattern, &mut matches)?;
    }
    if matches.is_empty() {
        Ok(format!("No matches for pattern '{}'", pattern))
    } else {
        Ok(matches.join("\n"))
    }
}

fn search_dir(dir: &std::path::Path, pattern: &str, out: &mut Vec<String>) -> Result<(), AgentError> {
    let entries = std::fs::read_dir(dir).map_err(|e| AgentError::Message(format!("search failed: {e}")))?;
    for entry in entries {
        let entry = entry.map_err(|e| AgentError::Message(format!("entry error: {e}")))?;
        let path = entry.path();
        if path.is_file() {
            if let Ok(content) = std::fs::read_to_string(&path) {
                for (idx, line) in content.lines().enumerate() {
                    if line.contains(pattern) {
                        out.push(format!("{}:{}: {}", path.display(), idx + 1, line));
                    }
                }
            }
        }
    }
    Ok(())
}

fn search_recursive(dir: &std::path::Path, pattern: &str, out: &mut Vec<String>) -> Result<(), AgentError> {
    let entries = std::fs::read_dir(dir).map_err(|e| AgentError::Message(format!("search failed: {e}")))?;
    for entry in entries {
        let entry = entry.map_err(|e| AgentError::Message(format!("entry error: {e}")))?;
        let path = entry.path();
        let meta = entry.metadata().map_err(|e| AgentError::Message(format!("meta error: {e}")))?;
        if meta.is_dir() {
            search_recursive(&path, pattern, out)?;
        } else if meta.is_file() {
            if let Ok(content) = std::fs::read_to_string(&path) {
                for (idx, line) in content.lines().enumerate() {
                    if line.contains(pattern) {
                        out.push(format!("{}:{}: {}", path.display(), idx + 1, line));
                    }
                }
            }
        }
    }
    Ok(())
}
