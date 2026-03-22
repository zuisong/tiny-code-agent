//! Tools module for tiny-code-agent
//!
//! This module provides the core tools used by the agent:
//! - `bash`: Execute shell commands
//! - `file`: File operations (read, write, edit, delete)
//! - `search`: File searching and listing
//!
//! All tools are registered through the `ToolRegistry`.

pub mod bash;
pub mod file;
pub mod registry;
pub mod search;
pub mod skill;

// Re-export commonly used types
pub use bash::BashTool;
pub use file::{
    CreateDirectoryTool, DeleteFileTool, EditFileTool, MoveFileTool, ReadFileTool, WriteFileTool,
};
pub use registry::{ToolRegistry, ToolRegistryExt};
pub use search::{ListFilesTool, SearchFilesTool};
pub use skill::LoadSkillTool;
