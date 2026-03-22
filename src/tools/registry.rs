//! Tool registry for managing all available tools
//!
//! The ToolRegistry provides a centralized way to track tool definitions,
//! names, and registration status for the agent's tools.

use std::collections::HashSet;

/// Tool registry for managing tool metadata
///
/// This registry maintains a collection of tool names for tracking
/// which tools are available to the agent.
#[derive(Clone)]
pub struct ToolRegistry {
    /// Set of registered tool names
    tools: HashSet<String>,
}

impl ToolRegistry {
    /// Create a new empty tool registry
    pub fn new() -> Self {
        Self {
            tools: HashSet::new(),
        }
    }

    /// Register a tool by name
    ///
    /// # Arguments
    /// * `name` - The unique name for this tool
    pub fn register(&mut self, name: String) {
        self.tools.insert(name);
    }

    /// Check if a tool is registered
    pub fn has_tool(&self, name: &str) -> bool {
        self.tools.contains(name)
    }

    /// Get all registered tool names
    ///
    /// Returns a vector of tool names in no particular order.
    pub fn tool_names(&self) -> Vec<String> {
        self.tools.iter().cloned().collect()
    }

    /// Get the count of registered tools
    pub fn count(&self) -> usize {
        self.tools.len()
    }
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Extension trait for ToolRegistry to register built-in tools
pub trait ToolRegistryExt {
    /// Register all built-in tool names
    ///
    /// This method registers the standard tool names:
    /// - bash: Shell command execution
    /// - read_file: Read file contents
    /// - write_file: Write file contents
    /// - edit_file: Edit file contents
    /// - delete_file: Delete files
    /// - list_files: List directory contents
    /// - search_files: Search for patterns in files
    fn register_builtin_tools(&mut self);
}

impl ToolRegistryExt for ToolRegistry {
    fn register_builtin_tools(&mut self) {
        // Register all built-in tool names
        self.register("bash".to_string());
        self.register("read_file".to_string());
        self.register("write_file".to_string());
        self.register("edit_file".to_string());
        self.register("delete_file".to_string());
        self.register("list_files".to_string());
        self.register("search_files".to_string());
        self.register("create_directory".to_string());
        self.register("move_file".to_string());
    }
}

/// Helper function to create all built-in tool definitions
///
/// Returns a vector of tuples containing tool name and definition.
/// This is meant to be used with the agent builder.
pub fn builtin_tool_definitions() -> Vec<(&'static str, serde_json::Value)> {
    vec![
        (
            "bash",
            serde_json::json!({
                "name": "bash",
                "description": "Run a shell command inside the current workspace. Use this to inspect files, run tests, format code, and perform coding work. Destructive or privileged commands are blocked.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": {
                            "type": "string",
                            "description": "A shell command to run in the workspace."
                        }
                    },
                    "required": ["command"]
                }
            }),
        ),
        (
            "read_file",
            serde_json::json!({
                "name": "read_file",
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
            }),
        ),
        (
            "write_file",
            serde_json::json!({
                "name": "write_file",
                "description": "Write a full file inside the workspace. Creates parent directories when needed.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {
                            "type": "string",
                            "description": "Relative path inside the workspace for the directory to create."
                        },
                        "content": {
                            "type": "string",
                            "description": "Entire file contents."
                        }
                    },
                    "required": ["path", "content"]
                }
            }),
        ),
        (
            "edit_file",
            serde_json::json!({
                "name": "edit_file",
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
            }),
        ),
        (
            "delete_file",
            serde_json::json!({
                "name": "delete_file",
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
            }),
        ),
        (
            "list_files",
            serde_json::json!({
                "name": "list_files",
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
            }),
        ),
        (
            "search_files",
            serde_json::json!({
                "name": "search_files",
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
            }),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_registry_new() {
        let registry = ToolRegistry::new();
        assert_eq!(registry.count(), 0);
        assert!(registry.tool_names().is_empty());
    }

    #[test]
    fn test_registry_default() {
        let registry = ToolRegistry::default();
        assert_eq!(registry.count(), 0);
    }

    #[test]
    fn test_registry_register() {
        let mut registry = ToolRegistry::new();
        registry.register("test_tool".to_string());

        assert_eq!(registry.count(), 1);
        assert!(registry.has_tool("test_tool"));
    }

    #[test]
    fn test_registry_tool_names() {
        let mut registry = ToolRegistry::new();
        registry.register("tool1".to_string());
        registry.register("tool2".to_string());
        registry.register("tool3".to_string());

        let names = registry.tool_names();
        assert_eq!(names.len(), 3);
        assert!(names.contains(&"tool1".to_string()));
        assert!(names.contains(&"tool2".to_string()));
        assert!(names.contains(&"tool3".to_string()));
    }

    #[test]
    fn test_registry_builtin_tools() {
        let mut registry = ToolRegistry::new();
        registry.register_builtin_tools();

        // Check that standard tools are registered
        assert!(registry.has_tool("bash"));
        assert!(registry.has_tool("read_file"));
        assert!(registry.has_tool("write_file"));
        assert!(registry.has_tool("edit_file"));
        assert!(registry.has_tool("delete_file"));
        assert!(registry.has_tool("list_files"));
        assert!(registry.has_tool("search_files"));

        assert!(registry.count() >= 7);
    }

    #[test]
    fn test_builtin_tool_definitions() {
        let defs = builtin_tool_definitions();

        // Check we have definitions for all standard tools
        assert!(defs.iter().any(|(name, _)| name == &"bash"));
        assert!(defs.iter().any(|(name, _)| name == &"read_file"));
        assert!(defs.iter().any(|(name, _)| name == &"write_file"));
        assert!(defs.iter().any(|(name, _)| name == &"edit_file"));
        assert!(defs.iter().any(|(name, _)| name == &"delete_file"));
        assert!(defs.iter().any(|(name, _)| name == &"list_files"));
        assert!(defs.iter().any(|(name, _)| name == &"search_files"));

        // Verify each definition has required fields
        for (_name, def) in &defs {
            assert!(def.is_object());
            assert!(def.get("name").is_some());
            assert!(def.get("description").is_some());
            assert!(def.get("parameters").is_some());
        }
    }
}
