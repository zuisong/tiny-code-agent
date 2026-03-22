//! Path handling utilities

use std::path::{Component, Path, PathBuf};
use crate::AgentError;

/// Normalize a path and ensure it's within the workspace
///
/// # Safety
/// - Rejects absolute paths
/// - Rejects paths with `..` (path traversal)
/// - Ensures the final path is within the workspace directory
pub fn safe_path(workdir: &Path, input: &str) -> Result<PathBuf, AgentError> {
    // Normalize the input path
    let normalized = input.replace("\\\\", "/");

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

/// Normalize a path string (replace backslashes with forward slashes)
pub fn normalize_path(input: &str) -> String {
    input.replace("\\\\", "/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn test_safe_path_normal() {
        let workdir = env::temp_dir();
        // Create a temporary directory first
        let test_dir = workdir.join("test_safe_path");
        std::fs::create_dir_all(&test_dir).unwrap();
        let test_file = test_dir.join("file.txt");
        std::fs::write(&test_file, "test").unwrap();
        
        let result = safe_path(&workdir, "test_safe_path/file.txt").unwrap();
        // Canonicalize workdir for comparison (macOS has /var/folders -> /private/var/folders symlink)
        let workdir_canonical = workdir.canonicalize().unwrap();
        assert!(result.starts_with(&workdir_canonical));
        
        // Cleanup
        std::fs::remove_dir_all(&test_dir).ok();
    }

    #[test]
    fn test_safe_path_traversal() {
        let workdir = env::temp_dir();
        let result = safe_path(&workdir, "../etc/passwd");
        assert!(result.is_err());
    }

    #[test]
    fn test_safe_path_absolute() {
        let workdir = env::temp_dir();
        let result = safe_path(&workdir, "/etc/passwd");
        assert!(result.is_err());
    }

    #[test]
    fn test_normalize_path() {
        assert_eq!(normalize_path("foo\\\\bar"), "foo/bar");
        assert_eq!(normalize_path("foo/bar"), "foo/bar");
    }
}