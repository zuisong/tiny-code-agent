//! tiny-code-agent library
//!
//! Core types and utilities for the AI code agent.

use std::path::PathBuf;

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

// Modules
pub mod utils;
pub mod tools;

// Re-export utilities for convenience
pub use utils::{safe_path, normalize_path, truncate_lines, truncate_bytes, truncate_chars};
pub use tools::{ToolRegistry, ToolRegistryExt};