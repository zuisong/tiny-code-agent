//! tiny-code-agent library
//!
//! Core types and utilities for the AI code agent.

use std::path::PathBuf;

pub const DEFAULT_MAX_TURNS: usize = 32;
pub const DEFAULT_OUTPUT_LIMIT: usize = 16_000;
pub const DEFAULT_READ_LIMIT: usize = 400;

pub fn json_schema_for<T: schemars::JsonSchema>() -> serde_json::Value {
    serde_json::to_value(schemars::schema_for!(T)).expect("json schema should serialize")
}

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
pub mod agent;
pub mod config;
pub mod context;
pub mod mcp;
pub mod session;
pub mod skills;
pub mod tools;
pub mod utils;

// Re-export utilities for convenience
pub use tools::{ToolRegistry, ToolRegistryExt};
pub use utils::{normalize_path, safe_path, truncate_bytes, truncate_chars, truncate_lines};
