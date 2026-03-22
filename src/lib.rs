//! tiny-code-agent library
//!
//! Core types and utilities for the AI code agent.

use std::path::{Component, Path, PathBuf};

pub const DEFAULT_MAX_TURNS: usize = 1000;
pub const DEFAULT_OUTPUT_LIMIT: usize = 16_000;
pub const DEFAULT_READ_LIMIT: usize = 400;

/// Agent state shared across tools
#[derive(Clone)]
pub struct AgentState {
    pub workdir: PathBuf,
    pub shell_path: String,
    pub shell_name: String,
    pub max_output_bytes: usize,
}

/// Agent error type
#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("{0}")]
    Message(String),
}

/// Normalize a path and ensure it's within the workspace
pub fn safe_path(workdir: &Path, input: &str) -> Result<PathBuf, AgentError> {
    // Normalize the input path
    let normalized = input.replace('\\', "/");

    // Split into components
    let path = PathBuf::from(&normalized);

    // Check for path traversal
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => {
                return Err(AgentError::Message(format!(
                    "Path '{input}' contains absolute path component"
                )));
            }
            Component::ParentDir => {
                return Err(AgentError::Message(format!(
                    "Path '{input}' contains '..' (path traversal not allowed)"
                )));
            }
            Component::Normal(c) => {
                result.push(c);
            }
            Component::CurDir => {
                // Ignore '.'
            }
        }
    }

    // Join with workdir
    let full_path = workdir.join(&result);

    // Ensure the result is still within workdir
    let full_path = full_path.canonicalize().map_err(|e| {
        AgentError::Message(format!("Path resolution failed for '{}': {}", input, e))
    })?;

    let workdir_abs = workdir.canonicalize().map_err(|e| {
        AgentError::Message(format!("Workdir resolution failed: {}", e))
    })?;

    if !full_path.starts_with(&workdir_abs) {
        return Err(AgentError::Message(format!(
            "Path '{}' is outside the workspace",
            input
        )));
    }

    Ok(full_path)
}

/// Truncate text to a maximum number of lines
pub fn truncate_lines(text: &str, max_lines: usize, max_bytes: usize) -> String {
    let lines: Vec<&str> = text.lines().take(max_lines).collect();
    let truncated = lines.join("\n");

    if truncated.len() > max_bytes {
        truncate_bytes(&truncated, max_bytes)
    } else {
        truncated
    }
}

/// Truncate text to a maximum number of bytes
pub fn truncate_bytes(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }

    // Find the last complete character boundary within max_bytes
    let mut end = max_bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }

    format!("{}... [truncated]", &text[..end])
}

/// Truncate text to a maximum number of characters (chars, not bytes)
pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }

    let result: String = text.chars().take(max_chars).collect();
    format!("{}... [truncated]", result)
}