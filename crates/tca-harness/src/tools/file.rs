use std::sync::Arc;

use futures::future::BoxFuture;
use serde::Deserialize;

use tca_agent_core::types::{AbortSignal, AgentTool, AgentToolResult, AgentToolUpdateCallback, ToolResultContent};

use crate::error::AgentError;
use crate::state::HarnessState as AgentState;
use crate::tools::edit_diff::{apply_edits_to_normalized_content, detect_line_ending, normalize_to_lf, restore_line_endings, strip_bom, Edit};
use crate::tools::file_mutation::with_file_mutation_queue;
use crate::tools::path::{resolve_read_tool_path, resolve_tool_path};
use crate::tools::truncate::{truncate_head, DEFAULT_MAX_BYTES, DEFAULT_MAX_LINES, format_size};

// ---------- Read ----------

#[derive(Debug, Deserialize)]
pub struct ReadFileArgs {
    pub path: String,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
}

pub fn create_read_tool(state: Arc<AgentState>) -> AgentTool {
    AgentTool {
        name: "read".into(),
        label: "read".into(),
        description: format!("Read the contents of a file. Supports text files and images. Output is truncated to {} lines or {}KB. Use offset/limit for large files.", DEFAULT_MAX_LINES, DEFAULT_MAX_BYTES / 1024),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Path to the file" },
                "offset": { "type": "integer", "description": "Line to start reading from (1-indexed)" },
                "limit": { "type": "integer", "description": "Max lines to read" }
            },
            "required": ["path"]
        }),
        execution_mode: None,
        executionMode: None,
        prepare_arguments: None,
        prepareArguments: None,
        execute: Arc::new(move |_id: String, args: serde_json::Value, _signal: Option<AbortSignal>, _on_update: Option<AgentToolUpdateCallback>| {
            let state = Arc::clone(&state);
            Box::pin(async move {
                let parsed: ReadFileArgs = serde_json::from_value(args).map_err(|e| anyhow::anyhow!(AgentError::Message(format!("invalid args: {e}"))))?;
                let out = do_read(&state, parsed).await.map_err(|e| anyhow::anyhow!(e))?;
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

async fn do_read(state: &AgentState, args: ReadFileArgs) -> Result<String, AgentError> {
    let abs = resolve_read_tool_path(state, &args.path)?;
    let bytes = tokio::fs::read(&abs).await.map_err(|e| AgentError::Message(format!("read failed for {}: {e}", args.path)))?;
    let text = String::from_utf8(bytes).map_err(|_| AgentError::Message(format!("read: {} is binary, use bash to inspect", args.path)))?;
    let all_lines: Vec<&str> = text.split('\n').collect();
    let total_lines = if text.is_empty() { 0 } else { all_lines.len() };
    let start = args.offset.map(|o| if o == 0 { 0 } else { o - 1 }).unwrap_or(0);
    if start >= total_lines && total_lines != 0 {
        return Err(AgentError::Message(format!("Offset {} is beyond end of file ({} lines total)", args.offset.unwrap_or(0), total_lines)));
    }
    let selected: String = if let Some(lim) = args.limit {
        let end = (start + lim).min(total_lines);
        all_lines[start..end].join("\n")
    } else {
        all_lines[start..].join("\n")
    };
    let truncation = truncate_head(&selected, DEFAULT_MAX_LINES, DEFAULT_MAX_BYTES);
    let mut out = if truncation.first_line_exceeds_limit {
        format!("[Line {} is {}, exceeds {} limit. Use bash: sed -n '{}p' {} | head -c {}]", start + 1, format_size(truncation.total_bytes), format_size(DEFAULT_MAX_BYTES), start + 1, args.path, DEFAULT_MAX_BYTES)
    } else if truncation.truncated {
        let end_display = start + truncation.output_lines;
        let mut s = truncation.content;
        if truncation.truncated_by.as_deref() == Some("lines") {
            s.push_str(&format!("\n\n[Showing lines {}-{} of {}. Use offset={} to continue.]", start + 1, end_display, total_lines, end_display + 1));
        } else {
            s.push_str(&format!("\n\n[Showing lines {}-{} of {} ({} limit). Use offset={} to continue.]", start + 1, end_display, total_lines, format_size(DEFAULT_MAX_BYTES), end_display + 1));
        }
        s
    } else if args.limit.is_some() && start + args.limit.unwrap_or(0) < total_lines {
        let remaining = total_lines - (start + args.limit.unwrap());
        let next = start + args.limit.unwrap() + 1;
        format!("{}\n\n[{} more lines in file. Use offset={} to continue.]", truncation.content, remaining, next)
    } else {
        truncation.content
    };
    Ok(out)
}

pub fn create_read_alias_tool(state: Arc<AgentState>) -> AgentTool {
    let mut t = create_read_tool(state);
    t.name = "read_file".into();
    t.label = "read_file".into();
    t
}

// ---------- Write ----------

#[derive(Debug, Deserialize)]
pub struct WriteFileArgs {
    pub path: String,
    pub content: String,
}

pub fn create_write_tool(state: Arc<AgentState>) -> AgentTool {
    AgentTool {
        name: "write".into(),
        label: "write".into(),
        description: "Write content to a file. Creates the file if it doesn't exist, overwrites if it does. Automatically creates parent directories.".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Path to the file" },
                "content": { "type": "string", "description": "Full file contents" }
            },
            "required": ["path", "content"]
        }),
        execution_mode: None,
        executionMode: None,
        prepare_arguments: None,
        prepareArguments: None,
        execute: Arc::new(move |_id: String, args: serde_json::Value, _signal: Option<AbortSignal>, _on_update: Option<AgentToolUpdateCallback>| {
            let state = Arc::clone(&state);
            Box::pin(async move {
                let parsed: WriteFileArgs = serde_json::from_value(args).map_err(|e| anyhow::anyhow!(AgentError::Message(format!("invalid args: {e}"))))?;
                let out = do_write(&state, parsed).await.map_err(|e| anyhow::anyhow!(e))?;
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

async fn do_write(state: &AgentState, args: WriteFileArgs) -> Result<String, AgentError> {
    let abs = resolve_tool_path(state, &args.path)?;
    let content = args.content.clone();
    let path_clone = abs.clone();
    with_file_mutation_queue(&path_clone, async {
        if let Some(parent) = path_clone.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(|e| AgentError::Message(format!("write could not create parent dirs for {}: {e}", args.path)))?;
        }
        tokio::fs::write(&path_clone, content.as_bytes()).await.map_err(|e| AgentError::Message(format!("write failed for {}: {e}", args.path)))?;
        Ok::<String, AgentError>(format!("Successfully wrote {} bytes to {}", content.len(), args.path))
    }).await
}

pub fn create_write_alias_tool(state: Arc<AgentState>) -> AgentTool {
    let mut t = create_write_tool(state);
    t.name = "write_file".into();
    t.label = "write_file".into();
    t
}

// ---------- Edit ----------

#[derive(Debug, Deserialize)]
pub struct EditFileArgs {
    pub path: String,
    pub edits: Option<Vec<EditArgs>>,
    #[serde(default, rename = "oldText", alias = "old_text")]
    pub old_text: Option<String>,
    #[serde(default, rename = "newText", alias = "new_text")]
    pub new_text: Option<String>,
    pub occurrence: Option<usize>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct EditArgs {
    #[serde(rename = "oldText", alias = "old_text")]
    pub old_text: String,
    #[serde(rename = "newText", alias = "new_text")]
    pub new_text: String,
}

pub fn create_edit_tool(state: Arc<AgentState>) -> AgentTool {
    AgentTool {
        name: "edit".into(),
        label: "edit".into(),
        description: "Edit a single file using exact text replacement. Every edits[].oldText must match a unique, non-overlapping region of the original file.".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Path to the file" },
                "edits": {
                    "type": "array",
                    "description": "List of edits",
                    "items": {
                        "type": "object",
                        "properties": {
                            "oldText": { "type": "string" },
                            "newText": { "type": "string" }
                        },
                        "required": ["oldText", "newText"]
                    }
                },
                "oldText": { "type": "string", "description": "Old text to replace" },
                "newText": { "type": "string", "description": "New text" },
                "occurrence": { "type": "integer", "description": "Occurrence index" }
            },
            "required": ["path"]
        }),
        execution_mode: None,
        executionMode: None,
        prepare_arguments: None,
        prepareArguments: None,
        execute: Arc::new(move |_id: String, args: serde_json::Value, _signal: Option<AbortSignal>, _on_update: Option<AgentToolUpdateCallback>| {
            let state = Arc::clone(&state);
            Box::pin(async move {
                let parsed: EditFileArgs = serde_json::from_value(args).map_err(|e| anyhow::anyhow!(AgentError::Message(format!("invalid args: {e}"))))?;
                let out = do_edit(&state, parsed).await.map_err(|e| anyhow::anyhow!(e))?;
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

async fn do_edit(state: &AgentState, args: EditFileArgs) -> Result<String, AgentError> {
    let mut edits: Vec<Edit> = Vec::new();
    if let Some(arr) = args.edits {
        for e in arr {
            edits.push(Edit { old_text: e.old_text, new_text: e.new_text });
        }
    }
    if let (Some(old), Some(new)) = (args.old_text.clone(), args.new_text.clone()) {
        edits.push(Edit { old_text: old, new_text: new });
    }
    if edits.is_empty() {
        return Err(AgentError::Message("edits must contain at least one replacement".into()));
    }
    let abs = resolve_tool_path(state, &args.path)?;
    let path_for_closure = abs.clone();
    let path_str = args.path.clone();
    let occurrence = args.occurrence;
    with_file_mutation_queue(&path_for_closure, async {
        let bytes = tokio::fs::read(&path_for_closure).await.map_err(|e| AgentError::Message(format!("edit failed to read {}: {e}", path_str)))?;
        let text = String::from_utf8(bytes).map_err(|_| AgentError::Message(format!("edit: {} is binary", path_str)))?;
        let (bom, content) = strip_bom(&text);
        let ending = detect_line_ending(&content);
        let normalized = normalize_to_lf(&content);
        if let Some(occ) = occurrence {
            if occ == 0 {
                return Err(AgentError::Message("occurrence must be 1 or greater".into()));
            }
            if edits.len() == 1 {
                let old = &edits[0].old_text;
                let mut start_idx = 0;
                let mut found_idx = None;
                for i in 1..=occ {
                    match normalized[start_idx..].find(old) {
                        Some(idx) => {
                            if i == occ {
                                found_idx = Some(start_idx + idx);
                                break;
                            }
                            start_idx += idx + old.len();
                        }
                        None => return Err(AgentError::Message(format!("edit could not find occurrence {} of old_text in {}", occ, path_str))),
                    }
                }
                if let Some(idx) = found_idx {
                    let mut new_normalized = String::with_capacity(normalized.len() - old.len() + edits[0].new_text.len());
                    new_normalized.push_str(&normalized[..idx]);
                    new_normalized.push_str(&edits[0].new_text);
                    new_normalized.push_str(&normalized[idx + old.len()..]);
                    let final_content = format!("{}{}", bom, restore_line_endings(new_normalized, ending));
                    tokio::fs::write(&path_for_closure, final_content.as_bytes()).await.map_err(|e| AgentError::Message(format!("edit failed to write {}: {e}", path_str)))?;
                    return Ok::<String, AgentError>(format!("Edited {} (occurrence {})", path_str, occ));
                }
            }
        }
        let (base, new_content) = apply_edits_to_normalized_content(&normalized, &edits, &path_str).map_err(|e| AgentError::Message(e))?;
        let final_content = format!("{}{}", bom, restore_line_endings(new_content, ending));
        tokio::fs::write(&path_for_closure, final_content.as_bytes()).await.map_err(|e| AgentError::Message(format!("edit failed to write {}: {e}", path_str)))?;
        Ok::<String, AgentError>(format!("Successfully replaced {} block(s) in {}.", edits.len(), path_str))
    }).await
}

pub fn create_edit_alias_tool(state: Arc<AgentState>) -> AgentTool {
    let mut t = create_edit_tool(state);
    t.name = "edit_file".into();
    t.label = "edit_file".into();
    t
}

// ---------- Delete / CreateDirectory / Move ----------

#[derive(Debug, Deserialize)]
pub struct DeleteFileArgs {
    pub path: String,
}

pub fn create_delete_tool(state: Arc<AgentState>) -> AgentTool {
    AgentTool {
        name: "delete_file".into(),
        label: "delete_file".into(),
        description: "Delete a file or empty directory.".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": { "path": { "type": "string", "description": "Path to the file" } },
            "required": ["path"]
        }),
        execution_mode: None,
        executionMode: None,
        prepare_arguments: None,
        prepareArguments: None,
        execute: Arc::new(move |_id: String, args: serde_json::Value, _signal: Option<AbortSignal>, _on_update: Option<AgentToolUpdateCallback>| {
            let state = Arc::clone(&state);
            Box::pin(async move {
                let parsed: DeleteFileArgs = serde_json::from_value(args).map_err(|e| anyhow::anyhow!(AgentError::Message(format!("invalid args: {e}"))))?;
                let abs = resolve_tool_path(&state, &parsed.path).map_err(|e| anyhow::anyhow!(e))?;
                let meta = tokio::fs::metadata(&abs).await.map_err(|e| anyhow::anyhow!(AgentError::Message(format!("delete: {} not found: {e}", parsed.path))))?;
                if meta.is_dir() {
                    tokio::fs::remove_dir(&abs).await.map_err(|e| anyhow::anyhow!(AgentError::Message(format!("delete dir failed: {e}"))))?;
                } else {
                    tokio::fs::remove_file(&abs).await.map_err(|e| anyhow::anyhow!(AgentError::Message(format!("delete failed: {e}"))))?;
                }
                Ok(AgentToolResult {
                    content: vec![ToolResultContent::Text { text: format!("Deleted {}", parsed.path) }],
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

#[derive(Debug, Deserialize)]
pub struct CreateDirectoryArgs {
    pub path: String,
}

pub fn create_directory_tool(state: Arc<AgentState>) -> AgentTool {
    AgentTool {
        name: "create_directory".into(),
        label: "create_directory".into(),
        description: "Create a directory, including parent directories.".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": { "path": { "type": "string", "description": "Path to the directory" } },
            "required": ["path"]
        }),
        execution_mode: None,
        executionMode: None,
        prepare_arguments: None,
        prepareArguments: None,
        execute: Arc::new(move |_id: String, args: serde_json::Value, _signal: Option<AbortSignal>, _on_update: Option<AgentToolUpdateCallback>| {
            let state = Arc::clone(&state);
            Box::pin(async move {
                let parsed: CreateDirectoryArgs = serde_json::from_value(args).map_err(|e| anyhow::anyhow!(AgentError::Message(format!("invalid args: {e}"))))?;
                let abs = resolve_tool_path(&state, &parsed.path).map_err(|e| anyhow::anyhow!(e))?;
                tokio::fs::create_dir_all(&abs).await.map_err(|e| anyhow::anyhow!(AgentError::Message(format!("mkdir failed: {e}"))))?;
                Ok(AgentToolResult {
                    content: vec![ToolResultContent::Text { text: format!("Created directory {}", parsed.path) }],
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

#[derive(Debug, Deserialize)]
pub struct MoveFileArgs {
    pub source: String,
    pub destination: String,
}

pub fn create_move_tool(state: Arc<AgentState>) -> AgentTool {
    AgentTool {
        name: "move_file".into(),
        label: "move_file".into(),
        description: "Move or rename a file or directory.".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "source": { "type": "string", "description": "Source path" },
                "destination": { "type": "string", "description": "Destination path" }
            },
            "required": ["source", "destination"]
        }),
        execution_mode: None,
        executionMode: None,
        prepare_arguments: None,
        prepareArguments: None,
        execute: Arc::new(move |_id: String, args: serde_json::Value, _signal: Option<AbortSignal>, _on_update: Option<AgentToolUpdateCallback>| {
            let state = Arc::clone(&state);
            Box::pin(async move {
                let parsed: MoveFileArgs = serde_json::from_value(args).map_err(|e| anyhow::anyhow!(AgentError::Message(format!("invalid args: {e}"))))?;
                let src = resolve_tool_path(&state, &parsed.source).map_err(|e| anyhow::anyhow!(e))?;
                let dst = resolve_tool_path(&state, &parsed.destination).map_err(|e| anyhow::anyhow!(e))?;
                if let Some(parent) = dst.parent() {
                    tokio::fs::create_dir_all(parent).await.map_err(|e| anyhow::anyhow!(AgentError::Message(format!("move: create parent failed: {e}"))))?;
                }
                tokio::fs::rename(&src, &dst).await.map_err(|e| anyhow::anyhow!(AgentError::Message(format!("move failed: {e}"))))?;
                Ok(AgentToolResult {
                    content: vec![ToolResultContent::Text { text: format!("Moved {} -> {}", parsed.source, parsed.destination) }],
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
