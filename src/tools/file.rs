//! File tools for reading, writing, editing, and deleting files
//!
//! Provides safe file operations with automatic parent directory creation
//! and path validation.

use std::fs;
use std::sync::Arc;

use crate::{AgentError, AgentState, DEFAULT_READ_LIMIT, safe_path, truncate_lines};

use rig::tool::Tool;
use serde::Deserialize;

/// Read file contents
#[derive(Clone)]
pub struct ReadFileTool {
    state: Arc<AgentState>,
}

impl ReadFileTool {
    pub fn new(state: Arc<AgentState>) -> Self {
        Self { state }
    }
}

#[derive(Debug, Deserialize)]
pub struct ReadFileArgs {
    path: String,
    limit: Option<usize>,
}

impl Tool for ReadFileTool {
    const NAME: &'static str = "read_file";
    type Error = AgentError;
    type Args = ReadFileArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> rig::completion::ToolDefinition {
        serde_json::from_value(serde_json::json!({
            "name": Self::NAME,
            "description": "Read a file from the workspace. Prefer this over shelling out for file contents.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Relative path inside the workspace."
                    },
                    "limit": {
                        "type": "integer",
                        "description": "Optional maximum number of lines to return."
                    }
                },
                "required": ["path"]
            }
        }))
        .expect("valid tool definition")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let path = safe_path(&self.state.workdir, &args.path)?;
        let text = fs::read_to_string(&path).map_err(|err| {
            AgentError::Message(format!("read_file failed for {}: {err}", args.path))
        })?;
        let limit = args.limit.unwrap_or(DEFAULT_READ_LIMIT);
        Ok(truncate_lines(&text, limit, self.state.max_output_bytes))
    }
}

/// Write file contents (creates parent directories automatically)
#[derive(Clone)]
pub struct WriteFileTool {
    state: Arc<AgentState>,
}

impl WriteFileTool {
    pub fn new(state: Arc<AgentState>) -> Self {
        Self { state }
    }
}

#[derive(Debug, Deserialize)]
pub struct WriteFileArgs {
    path: String,
    content: String,
}

impl Tool for WriteFileTool {
    const NAME: &'static str = "write_file";
    type Error = AgentError;
    type Args = WriteFileArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> rig::completion::ToolDefinition {
        serde_json::from_value(serde_json::json!({
            "name": Self::NAME,
            "description": "Write a full file inside the workspace. Creates parent directories when needed.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Relative path inside the workspace."
                    },
                    "content": {
                        "type": "string",
                        "description": "Entire file contents."
                    }
                },
                "required": ["path", "content"]
            }
        }))
        .expect("valid tool definition")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let path = safe_path(&self.state.workdir, &args.path)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| {
                AgentError::Message(format!(
                    "write_file could not create parent dirs for {}: {err}",
                    args.path
                ))
            })?;
        }
        fs::write(&path, args.content.as_bytes()).map_err(|err| {
            AgentError::Message(format!("write_file failed for {}: {err}", args.path))
        })?;
        Ok(format!(
            "Wrote {} bytes to {}",
            args.content.len(),
            args.path
        ))
    }
}

/// Edit file by replacing exact text occurrence
#[derive(Clone)]
pub struct EditFileTool {
    state: Arc<AgentState>,
}

impl EditFileTool {
    pub fn new(state: Arc<AgentState>) -> Self {
        Self { state }
    }
}

#[derive(Debug, Deserialize)]
pub struct EditFileArgs {
    path: String,
    old_text: String,
    new_text: String,
    occurrence: Option<usize>,
}

impl Tool for EditFileTool {
    const NAME: &'static str = "edit_file";
    type Error = AgentError;
    type Args = EditFileArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> rig::completion::ToolDefinition {
        serde_json::from_value(serde_json::json!({
            "name": Self::NAME,
            "description": "Replace an exact occurrence of old_text with new_text in a file. By default replaces the first occurrence, but you can specify which occurrence to replace using the occurrence parameter (1-indexed).",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Relative path inside the workspace."
                    },
                    "old_text": {
                        "type": "string",
                        "description": "Exact text to replace."
                    },
                    "new_text": {
                        "type": "string",
                        "description": "Replacement text."
                    },
                    "occurrence": {
                        "type": "integer",
                        "description": "Which occurrence to replace (1-indexed). Defaults to 1 (first occurrence)."
                    }
                },
                "required": ["path", "old_text", "new_text"]
            }
        }))
        .expect("valid tool definition")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let path = safe_path(&self.state.workdir, &args.path)?;
        let original = fs::read_to_string(&path).map_err(|err| {
            AgentError::Message(format!("edit_file failed to read {}: {err}", args.path))
        })?;

        let occurrence = args.occurrence.unwrap_or(1);
        if occurrence == 0 {
            return Err(AgentError::Message(
                "occurrence must be 1 or greater".to_string(),
            ));
        }

        // Find the n-th occurrence
        let mut start_idx = 0;
        let mut found_idx = None;

        for i in 1..=occurrence {
            match original[start_idx..].find(&args.old_text) {
                Some(idx) => {
                    if i == occurrence {
                        found_idx = Some(start_idx + idx);
                        break;
                    }
                    start_idx += idx + args.old_text.len();
                }
                None => {
                    return Err(AgentError::Message(format!(
                        "edit_file could not find occurrence {} of old_text in {}",
                        occurrence, args.path
                    )));
                }
            }
        }

        let Some(index) = found_idx else {
            return Err(AgentError::Message(format!(
                "edit_file could not find occurrence {} of old_text in {}",
                occurrence, args.path
            )));
        };

        let mut updated =
            String::with_capacity(original.len() - args.old_text.len() + args.new_text.len());
        updated.push_str(&original[..index]);
        updated.push_str(&args.new_text);
        updated.push_str(&original[index + args.old_text.len()..]);

        fs::write(&path, updated.as_bytes()).map_err(|err| {
            AgentError::Message(format!("edit_file failed to write {}: {err}", args.path))
        })?;

        Ok(format!("Edited {} (occurrence {})", args.path, occurrence))
    }
}

/// Delete a file
#[derive(Clone)]
pub struct DeleteFileTool {
    state: Arc<AgentState>,
}

impl DeleteFileTool {
    pub fn new(state: Arc<AgentState>) -> Self {
        Self { state }
    }
}

#[derive(Debug, Deserialize)]
pub struct DeleteFileArgs {
    path: String,
}

impl Tool for DeleteFileTool {
    const NAME: &'static str = "delete_file";
    type Error = AgentError;
    type Args = DeleteFileArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> rig::completion::ToolDefinition {
        serde_json::from_value(serde_json::json!({
            "name": Self::NAME,
            "description": "Delete a file from the workspace. Use with caution as this operation cannot be undone.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Relative path inside the workspace."
                    }
                },
                "required": ["path"]
            }
        }))
        .expect("valid tool definition")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let path = safe_path(&self.state.workdir, &args.path)?;

        // Safety check: prevent deleting important files
        let path_str = path.to_string_lossy().to_lowercase();
        if path_str.ends_with("cargo.toml")
            || path_str.ends_with("package.json")
            || path_str.contains(".git/")
        {
            return Err(AgentError::Message(format!(
                "delete_file blocked: {} appears to be an important project file",
                args.path
            )));
        }

        fs::remove_file(&path).map_err(|err| {
            AgentError::Message(format!("delete_file failed for {}: {err}", args.path))
        })?;

        Ok(format!("Deleted {}", args.path))
    }
}

/// Create a directory
#[derive(Clone)]
pub struct CreateDirectoryTool {
    state: Arc<AgentState>,
}

impl CreateDirectoryTool {
    pub fn new(state: Arc<AgentState>) -> Self {
        Self { state }
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateDirectoryArgs {
    path: String,
    recursive: Option<bool>,
}

impl Tool for CreateDirectoryTool {
    const NAME: &'static str = "create_directory";
    type Error = AgentError;
    type Args = CreateDirectoryArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> rig::completion::ToolDefinition {
        serde_json::from_value(serde_json::json!({
            "name": Self::NAME,
            "description": "Create a directory inside the workspace. Can create parent directories recursively.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Relative path inside the workspace for the directory to create."
                    },
                    "recursive": {
                        "type": "boolean",
                        "description": "If true, create parent directories as needed. Defaults to true."
                    }
                },
                "required": ["path"]
            }
        }))
        .expect("valid tool definition")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let path = safe_path(&self.state.workdir, &args.path)?;

        if path.exists() {
            return Err(AgentError::Message(format!(
                "create_directory failed: {} already exists",
                args.path
            )));
        }

        if args.recursive.unwrap_or(true) {
            fs::create_dir_all(&path).map_err(|err| {
                AgentError::Message(format!("create_directory failed for {}: {err}", args.path))
            })?;
        } else {
            let parent = path.parent().ok_or_else(|| {
                AgentError::Message(format!(
                    "create_directory failed: invalid path {}",
                    args.path
                ))
            })?;

            if !parent.exists() {
                return Err(AgentError::Message(format!(
                    "create_directory failed: parent directory does not exist for {}. Use recursive=true to create parent directories.",
                    args.path
                )));
            }

            fs::create_dir(&path).map_err(|err| {
                AgentError::Message(format!("create_directory failed for {}: {err}", args.path))
            })?;
        }

        Ok(format!("Created directory: {}", args.path))
    }
}

/// Move or rename a file/directory
#[derive(Clone)]
pub struct MoveFileTool {
    state: Arc<AgentState>,
}

impl MoveFileTool {
    pub fn new(state: Arc<AgentState>) -> Self {
        Self { state }
    }
}

#[derive(Debug, Deserialize)]
pub struct MoveFileArgs {
    source: String,
    destination: String,
}

impl Tool for MoveFileTool {
    const NAME: &'static str = "move_file";
    type Error = AgentError;
    type Args = MoveFileArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> rig::completion::ToolDefinition {
        serde_json::from_value(serde_json::json!({
            "name": Self::NAME,
            "description": "Move or rename a file or directory within the workspace. Will not overwrite an existing destination.",
            "parameters": {
                "type": "object",
                "properties": {
                    "source": {
                        "type": "string",
                        "description": "Source path relative to the workspace."
                    },
                    "destination": {
                        "type": "string",
                        "description": "Destination path relative to the workspace."
                    }
                },
                "required": ["source", "destination"]
            }
        }))
        .expect("valid tool definition")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let source = safe_path(&self.state.workdir, &args.source)?;
        let destination = safe_path(&self.state.workdir, &args.destination)?;

        if !source.exists() {
            return Err(AgentError::Message(format!(
                "move_file failed: source {} does not exist",
                args.source
            )));
        }

        if destination.exists() {
            return Err(AgentError::Message(format!(
                "move_file failed: destination {} already exists",
                args.destination
            )));
        }

        fs::rename(&source, &destination).map_err(|err| {
            AgentError::Message(format!(
                "move_file failed to move {} to {}: {err}",
                args.source, args.destination
            ))
        })?;

        Ok(format!("Moved {} to {}", args.source, args.destination))
    }
}
