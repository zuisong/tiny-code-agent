//! Tools module for tiny-code-agent
//!
//! This module provides the core tools used by the agent:
//! - `bash`: Execute shell commands
//! - `file`: File operations (read, write, edit, delete)
//! - `search`: File searching and listing
//!
//! All tools are registered through the `ToolRegistry`.

pub mod bash;
pub mod edit_diff;
pub mod file;
pub mod file_mutation;
pub mod path;
pub mod registry;
pub mod search;
pub mod skill;
pub mod truncate;

// Re-export commonly used types
pub use bash::BashTool;
pub use file::{
    CreateDirectoryTool, DeleteFileTool, EditFileAliasTool, EditFileTool, MoveFileTool, ReadFileAliasTool,
    ReadFileTool, WriteFileAliasTool, WriteFileTool,
};
pub use registry::{ToolRegistry, ToolRegistryExt};
pub use search::{ListFilesTool, SearchFilesTool};
pub use skill::LoadSkillTool;
