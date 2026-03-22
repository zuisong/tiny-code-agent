//! Search and listing tools for finding files and content
//!
//! Provides directory listing and file content searching capabilities.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use crate::{AgentError, AgentState, safe_path};

use rig::tool::Tool;
use serde::Deserialize;

/// List files in a directory
#[derive(Clone)]
pub struct ListFilesTool {
    state: Arc<AgentState>,
}

impl ListFilesTool {
    pub fn new(state: Arc<AgentState>) -> Self {
        Self { state }
    }
}

#[derive(Debug, Deserialize)]
pub struct ListFilesArgs {
    path: Option<String>,
    recursive: Option<bool>,
}

impl Tool for ListFilesTool {
    const NAME: &'static str = "list_files";
    type Error = AgentError;
    type Args = ListFilesArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> rig::completion::ToolDefinition {
        serde_json::from_value(serde_json::json!({
            "name": Self::NAME,
            "description": "List files and directories in the workspace. Can list recursively to explore the project structure.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Relative path inside the workspace. Defaults to current directory."
                    },
                    "recursive": {
                        "type": "boolean",
                        "description": "If true, list files recursively. Defaults to false."
                    }
                },
                "required": []
            }
        }))
        .expect("valid tool definition")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let path_str = args.path.unwrap_or(".".to_string());
        let base_path = safe_path(&self.state.workdir, &path_str)?;

        let recursive = args.recursive.unwrap_or(false);

        if recursive {
            list_recursive(&base_path)
        } else {
            list_directory(&base_path)
        }
    }
}

/// Search for content in files
#[derive(Clone)]
pub struct SearchFilesTool {
    state: Arc<AgentState>,
}

impl SearchFilesTool {
    pub fn new(state: Arc<AgentState>) -> Self {
        Self { state }
    }
}

#[derive(Debug, Deserialize)]
pub struct SearchFilesArgs {
    pattern: String,
    path: Option<String>,
    recursive: Option<bool>,
}

impl Tool for SearchFilesTool {
    const NAME: &'static str = "search_files";
    type Error = AgentError;
    type Args = SearchFilesArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> rig::completion::ToolDefinition {
        serde_json::from_value(serde_json::json!({
            "name": Self::NAME,
            "description": "Search for a pattern in files within the workspace. Can search recursively to find all matches.",
            "parameters": {
                "type": "object",
                "properties": {
                    "pattern": {
                        "type": "string",
                        "description": "The text pattern to search for in files."
                    },
                    "path": {
                        "type": "string",
                        "description": "Relative path inside the workspace to search. Defaults to current directory."
                    },
                    "recursive": {
                        "type": "boolean",
                        "description": "If true, search recursively in subdirectories. Defaults to false."
                    }
                },
                "required": ["pattern"]
            }
        }))
        .expect("valid tool definition")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let path_str = args.path.unwrap_or(".".to_string());
        let base_path = safe_path(&self.state.workdir, &path_str)?;

        let recursive = args.recursive.unwrap_or(false);

        if recursive {
            search_recursive(&base_path, &args.pattern)
        } else {
            search_directory(&base_path, &args.pattern)
        }
    }
}

/// List files in a single directory
fn list_directory(path: &Path) -> Result<String, AgentError> {
    let entries = fs::read_dir(path).map_err(|err| {
        AgentError::Message(format!(
            "list_files failed to read {}: {err}",
            path.display()
        ))
    })?;

    let mut files: Vec<String> = Vec::new();
    let mut dirs: Vec<String> = Vec::new();

    for entry in entries {
        let entry = entry.map_err(|err| {
            AgentError::Message(format!("list_files failed to read entry: {err}"))
        })?;

        let name = entry.file_name().to_string_lossy().to_string();

        let is_dir = match entry.file_type() {
            Ok(ft) => ft.is_dir(),
            Err(_) => false,
        };

        if is_dir {
            dirs.push(name);
        } else {
            files.push(name);
        }
    }

    dirs.sort();
    files.sort();

    let mut result = String::new();
    if !dirs.is_empty() {
        result.push_str("Directories:\n");
        for dir in dirs {
            result.push_str(&format!("  {dir}/\n"));
        }
    }
    if !files.is_empty() {
        if !result.is_empty() {
            result.push('\n');
        }
        result.push_str("Files:\n");
        for file in files {
            result.push_str(&format!("  {file}\n"));
        }
    }

    if result.is_empty() {
        result = "(empty directory)".to_string();
    }

    Ok(result)
}

/// List files recursively
fn list_recursive(path: &Path) -> Result<String, AgentError> {
    let mut result = String::new();

    fn visit(dir: &Path, prefix: &str, result: &mut String) -> std::io::Result<()> {
        let entries: Vec<_> = fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();

        for (i, entry) in entries.iter().enumerate() {
            let name = entry.file_name().to_string_lossy().to_string();
            let is_last = i == entries.len() - 1;
            let connector = if is_last { "└── " } else { "├── " };

            result.push_str(&format!("{}{}{}\n", prefix, connector, name));

            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                let child_prefix = format!("{}{}    ", prefix, "│");
                visit(&entry.path(), &child_prefix, result)?;
            }
        }

        Ok(())
    }

    visit(path, "", &mut result)
        .map_err(|err| AgentError::Message(format!("list_recursive failed: {err}")))?;

    if result.is_empty() {
        result = "(empty directory)".to_string();
    }

    Ok(result)
}

/// Search for pattern in a single directory
fn search_directory(path: &Path, pattern: &str) -> Result<String, AgentError> {
    let entries = fs::read_dir(path).map_err(|err| {
        AgentError::Message(format!(
            "search_files failed to read {}: {err}",
            path.display()
        ))
    })?;

    let mut matches: Vec<String> = Vec::new();

    for entry in entries {
        let entry = entry.map_err(|err| {
            AgentError::Message(format!("search_files failed to read entry: {err}"))
        })?;

        let file_type = entry.file_type().map_err(|err| {
            AgentError::Message(format!("search_files failed to get file type: {err}"))
        })?;

        if !file_type.is_file() {
            continue;
        }

        let path = entry.path();
        let parent = path.parent();
        let base = parent.unwrap_or(&path);
        let relative_path = path
            .strip_prefix(base)
            .unwrap_or(&path)
            .to_string_lossy()
            .to_string();

        match fs::read_to_string(&path) {
            Ok(content) => {
                if content.contains(pattern) {
                    matches.push(relative_path);
                }
            }
            Err(_) => {
                // Skip files that can't be read as text
                continue;
            }
        }
    }

    if matches.is_empty() {
        return Ok(format!(
            "No matches found for '{}' in {}",
            pattern,
            path.display()
        ));
    }

    matches.sort();
    Ok(format!(
        "Found {} matches for '{}' in:\n{}",
        matches.len(),
        pattern,
        matches
            .iter()
            .map(|m| format!("  {m}"))
            .collect::<Vec<_>>()
            .join("\n")
    ))
}

/// Search recursively
fn search_recursive(path: &Path, pattern: &str) -> Result<String, AgentError> {
    let mut matches: Vec<String> = Vec::new();

    fn visit(dir: &Path, pattern: &str, matches: &mut Vec<String>) -> std::io::Result<()> {
        let entries: Vec<_> = fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();

        for entry in entries {
            let file_type = entry.file_type()?;

            if file_type.is_dir() {
                visit(&entry.path(), pattern, matches)?;
            } else if file_type.is_file() {
                match fs::read_to_string(entry.path()) {
                    Ok(content) => {
                        if content.contains(pattern) {
                            matches.push(entry.path().to_string_lossy().to_string());
                        }
                    }
                    Err(_) => {
                        // Skip binary files
                        continue;
                    }
                }
            }
        }

        Ok(())
    }

    visit(path, pattern, &mut matches)
        .map_err(|err| AgentError::Message(format!("search_recursive failed: {err}")))?;

    if matches.is_empty() {
        return Ok(format!(
            "No matches found for '{}' in {}",
            pattern,
            path.display()
        ));
    }

    // Get relative paths
    let base_str = path.to_string_lossy().to_string();
    let mut relative_matches: Vec<String> = matches
        .iter()
        .filter_map(|m| m.strip_prefix(&base_str))
        .map(|m| m.trim_start_matches('/').to_string())
        .collect();

    relative_matches.sort();
    Ok(format!(
        "Found {} matches for '{}' in:\n{}",
        relative_matches.len(),
        pattern,
        relative_matches
            .iter()
            .map(|m| format!("  {m}"))
            .collect::<Vec<_>>()
            .join("\n")
    ))
}
